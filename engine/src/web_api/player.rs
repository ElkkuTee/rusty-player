use anyhow::Result;
use reqwest::Method;
use serde::Deserialize;

use super::WebApi;
use super::library::DEVICE_NAME;
use crate::player::{
    Command, Cover, Decorations, Entity, EntityPlayback, Identity, Options, Position, QueueEntry, Related, Repeat, Status, VisualIdentity,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Remote {
    pub device: String,
    pub status: Status,
    pub item: Option<Entity>,
    pub position: Position,
    pub volume: Option<u8>,
    pub options: Options,
    /// Only known of the player on this phone.
    pub upcoming: Vec<QueueEntry>,
}

#[derive(Deserialize)]
struct RDevice {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    is_active: bool,
    #[serde(default)]
    volume_percent: Option<u8>,
}

#[derive(Deserialize)]
struct RImage {
    url: String,
    #[serde(default)]
    width: Option<u32>,
}

#[derive(Deserialize)]
struct RRef {
    #[serde(default)]
    uri: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    images: Vec<RImage>,
}

/// The song that was asked for, when Spotify plays another release of it in this country.
#[derive(Deserialize)]
struct RLinked {
    #[serde(default)]
    uri: Option<String>,
}

#[derive(Deserialize)]
struct RItem {
    #[serde(default)]
    uri: String,
    #[serde(default)]
    linked_from: Option<RLinked>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    duration_ms: f64,
    #[serde(default)]
    artists: Vec<RRef>,
    #[serde(default)]
    album: Option<RRef>,
    #[serde(default)]
    show: Option<RRef>,
    #[serde(default)]
    images: Vec<RImage>,
}

#[derive(Deserialize)]
struct RState {
    device: RDevice,
    #[serde(default)]
    is_playing: bool,
    #[serde(default)]
    progress_ms: Option<f64>,
    #[serde(default)]
    timestamp: f64,
    #[serde(default)]
    shuffle_state: bool,
    #[serde(default)]
    repeat_state: String,
    #[serde(default)]
    item: Option<RItem>,
    /// Only the web player says this: nothing comes after the song.
    #[serde(default)]
    last: bool,
    /// Only the web player says this too: the next song or two.
    #[serde(default)]
    next: Vec<RItem>,
}

fn named(uri: &str, name: &str) -> Entity {
    Entity {
        uri: uri.to_owned(),
        decorations: Decorations { identity: Some(Identity { name: name.to_owned() }), ..Default::default() },
        ..Default::default()
    }
}

fn entity(i: RItem) -> Entity {
    let parent = i.album.as_ref().or(i.show.as_ref());
    let images = parent.map(|p| p.images.as_slice()).filter(|v| !v.is_empty()).unwrap_or(&i.images);
    let mut by_size: Vec<&RImage> = images.iter().collect();
    by_size.sort_by_key(|x| x.width.unwrap_or(0));
    let cover = |size: &str, img: Option<&&RImage>| img.map(|x| Cover { url: x.url.clone(), size: size.into() });
    let covers = [cover("small", by_size.first()), cover("large", by_size.last())].into_iter().flatten().collect();
    Entity {
        uri: i.linked_from.and_then(|l| l.uri).unwrap_or(i.uri),
        entity_type: "track".into(),
        decorations: Decorations {
            identity: Some(Identity { name: i.name }),
            visual_identity: Some(VisualIdentity { cover: covers }),
            creators: i.artists.iter().map(|a| Related { entity: Some(named(&a.uri, &a.name)) }).collect(),
            parent: parent.map(|p| Box::new(Related { entity: Some(named(&p.uri, &p.name)) })),
            playback: Some(EntityPlayback { duration_ms: i.duration_ms }),
        },
    }
}

fn entries(items: Vec<RItem>) -> Vec<QueueEntry> {
    items.into_iter().filter(|i| !i.uri.is_empty()).map(|i| QueueEntry { uid: String::new(), source: String::new(), item: entity(i) }).collect()
}

fn remote(s: RState) -> Remote {
    let repeat = match s.repeat_state.as_str() {
        "context" => Repeat::Context,
        "track" => Repeat::Track,
        _ => Repeat::Off,
    };
    Remote {
        device: s.device.name,
        status: if s.is_playing { Status::Playing } else { Status::Paused },
        item: s.item.map(entity),
        position: Position { position_ms: s.progress_ms.unwrap_or(0.0), timestamp_ms: s.timestamp, speed: 1.0 },
        volume: s.device.volume_percent,
        options: Options { shuffle: s.shuffle_state, repeat },
        upcoming: entries(s.next),
    }
}

/// What the web player on Android says about itself, and whether its list ends with this song.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn from_web_player(said: &str) -> Option<(Remote, bool)> {
    let s: RState = serde_json::from_str::<Option<RState>>(said).ok()??;
    let last = s.last;
    Some((remote(s), last))
}

/// The web player goes back here when its list is over.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn at_the_start(r: &Remote, uri: &str) -> bool {
    r.status == Status::Paused && r.position.position_ms == 0. && r.item.as_ref().is_some_and(|i| i.uri == uri)
}

/// Whether this song can be over. One that only starts to load also stops at 0:00 for a moment.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn ends(was: &Remote, uri: &str, skipped: bool) -> bool {
    let played = skipped || was.position.position_ms >= 3000.;
    was.status == Status::Playing && played && was.item.as_ref().is_some_and(|i| i.uri == uri)
}

/// One set of the DJ is about five songs.
const DJ_SKIPS: usize = 8;
const DJ_SKIP_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);
const DJ_LOOK_EVERY: std::time::Duration = std::time::Duration::from_millis(150);

impl WebApi {
    pub async fn devices(&self) -> Result<Vec<Device>> {
        #[derive(Deserialize)]
        struct R {
            #[serde(default)]
            devices: Vec<RDevice>,
        }
        let r: R = self.get("/me/player/devices", &[]).await?;
        Ok(r.devices
            .into_iter()
            .filter_map(|d| Some(Device { id: d.id?, name: d.name, kind: d.kind, active: d.is_active }))
            .collect())
    }

    pub async fn transfer(&self, device_id: &str) -> Result<()> {
        let body = serde_json::json!({ "device_ids": [device_id], "play": true });
        self.call(Method::PUT, "/me/player", &[], Some(&body)).await?;
        Ok(())
    }

    pub async fn remote_state(&self) -> Result<Option<Remote>> {
        #[cfg(target_os = "android")]
        if let Some(playing) = crate::web_player::now() {
            return Ok(Some(playing));
        }
        let res = self.call(Method::GET, "/me/player", &[("additional_types", "episode")], None).await?;
        let bytes = res.bytes().await?;
        if bytes.is_empty() {
            return Ok(None);
        }
        let s: RState = serde_json::from_slice(&bytes)?;
        Ok((s.device.name != DEVICE_NAME).then(|| remote(s)))
    }

    /// The songs that come next, as far as Spotify tells.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    /// The song that plays, or None while Spotify's DJ talks.
    async fn song_now(&self) -> Result<Option<String>> {
        #[derive(Deserialize)]
        struct Item {
            uri: String,
        }
        #[derive(Deserialize)]
        struct Now {
            item: Option<Item>,
        }
        let now: Now = self.get("/me/player", &[]).await?;
        Ok(now.item.map(|i| i.uri))
    }

    /// Spotify has no button for this, so it skips until the DJ talks again, which is where its next genre begins.
    pub async fn switch_genre(&self) -> Result<bool> {
        let mut was = self.song_now().await?;
        let mut in_song = was.is_some();
        for _ in 0..DJ_SKIPS {
            self.remote_command(&Command::SkipNext).await?;
            // Each skip has to land first, or the talk would be skipped too.
            let (sent, mut now) = (std::time::Instant::now(), was.clone());
            while now == was && sent.elapsed() < DJ_SKIP_WITHIN {
                tokio::time::sleep(DJ_LOOK_EVERY).await;
                now = self.song_now().await?;
            }
            if now.is_none() && in_song {
                return Ok(true);
            }
            in_song |= now.is_some();
            was = now;
        }
        Ok(false)
    }

    pub async fn up_next(&self) -> Result<Vec<QueueEntry>> {
        #[derive(Deserialize)]
        struct R {
            #[serde(default)]
            queue: Vec<RItem>,
        }
        let r: R = self.get("/me/player/queue", &[]).await?;
        Ok(entries(r.queue))
    }

    pub async fn remote_command(&self, cmd: &Command) -> Result<()> {
        let on = |b: bool| if b { "true" } else { "false" };
        let (method, path, query): (Method, &str, Vec<(&str, String)>) = match cmd {
            Command::Play { uri: None } => (Method::PUT, "/me/player/play", vec![]),
            Command::Pause => (Method::PUT, "/me/player/pause", vec![]),
            Command::SkipNext => (Method::POST, "/me/player/next", vec![]),
            Command::SkipPrev => (Method::POST, "/me/player/previous", vec![]),
            Command::Seek { position_ms } => (Method::PUT, "/me/player/seek", vec![("position_ms", position_ms.to_string())]),
            Command::SetVolume { volume } => (Method::PUT, "/me/player/volume", vec![("volume_percent", volume.to_string())]),
            Command::SetShuffle { enabled } => (Method::PUT, "/me/player/shuffle", vec![("state", on(*enabled).into())]),
            Command::SetRepeatContext { enabled } => {
                (Method::PUT, "/me/player/repeat", vec![("state", if *enabled { "context" } else { "off" }.into())])
            }
            Command::SetRepeatTrack { enabled } => {
                (Method::PUT, "/me/player/repeat", vec![("state", if *enabled { "track" } else { "off" }.into())])
            }
            Command::AddToQueue { uri } => (Method::POST, "/me/player/queue", vec![("uri", uri.clone())]),
            _ => return Ok(()),
        };
        let query: Vec<(&str, &str)> = query.iter().map(|(k, v)| (*k, v.as_str())).collect();
        self.call(method, path, &query, None).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_web_player_tells_what_plays() {
        let said = |paused: bool, last: bool| {
            format!(
                r#"{{"device":{{"name":"Rusty Player phone"}},"is_playing":{},"progress_ms":1500,"timestamp":1,"shuffle_state":true,"repeat_state":"context",
                    "item":{{"uri":"spotify:track:t","linked_from":{{"uri":null,"id":null}},"name":"T","duration_ms":200000,"artists":[{{"name":"A","uri":"spotify:artist:a"}}],
                      "album":{{"uri":"spotify:album:b","name":"B","images":[{{"url":"mid","height":300,"width":300}},{{"url":"small","height":64,"width":64}},{{"url":"big","height":640,"width":640}}]}}}},
                    "next":[{{"uri":"spotify:track:other","linked_from":{{"uri":"spotify:track:n"}},"name":"N","artists":[{{"name":"C"}}]}}],"last":{last}}}"#,
                !paused
            )
        };
        let (r, last) = from_web_player(&said(false, false)).unwrap();
        let item = r.item.unwrap();
        assert_eq!((r.status, last, r.position.position_ms), (Status::Playing, false, 1500.));
        assert_eq!((item.name(), item.artists().as_str(), item.album(), item.cover("large"), item.duration_ms()), ("T", "A", "B", Some("big"), 200_000.));
        assert!(r.options.shuffle && r.options.repeat == Repeat::Context);
        assert!(r.upcoming.len() == 1 && r.upcoming[0].item.uri == "spotify:track:n" && r.upcoming[0].item.name() == "N" && r.upcoming[0].item.artists() == "C");
        let (r, last) = from_web_player(&said(true, true)).unwrap();
        assert!(r.status == Status::Paused && last);
        assert!(from_web_player("null").is_none(), "another device plays");
        let at = |paused: bool, ms: &str| from_web_player(&said(paused, true).replace("1500", ms)).unwrap().0;
        assert!(at_the_start(&at(true, "0"), "spotify:track:t") && !at_the_start(&at(false, "0"), "spotify:track:t"));
        assert!(ends(&at(false, "199000"), "spotify:track:t", false), "the song was over");
        assert!(!ends(&at(false, "200"), "spotify:track:t", false), "it only starts to load");
        assert!(ends(&at(false, "200"), "spotify:track:t", true), "the person skipped it");
        assert!(!ends(&at(false, "199000"), "spotify:track:other", false));
    }

    #[test]
    fn remote_state_maps_to_player_entity() {
        let s: RState = serde_json::from_str(
            r#"{"device":{"id":"d","name":"Phone","type":"Smartphone","is_active":true,"volume_percent":70},
                "is_playing":true,"progress_ms":5000,"timestamp":1,"shuffle_state":true,"repeat_state":"track",
                "item":{"uri":"spotify:track:t","name":"T","duration_ms":200000,
                  "artists":[{"uri":"spotify:artist:a","name":"A"}],
                  "album":{"uri":"spotify:album:b","name":"B","images":[{"url":"big","width":640},{"url":"small","width":64}]}}}"#,
        )
        .unwrap();
        let r = remote(s);
        let item = r.item.unwrap();
        assert_eq!((r.device.as_str(), r.status, r.volume, r.options.repeat), ("Phone", Status::Playing, Some(70), Repeat::Track));
        assert_eq!((item.name(), item.artists().as_str(), item.duration_ms()), ("T", "A", 200000.0));
        assert_eq!((item.cover("small"), item.cover("large")), (Some("small"), Some("big")));
        assert_eq!((item.album_uri(), item.artist_uri()), (Some("spotify:album:b"), Some("spotify:artist:a")));
    }
}
