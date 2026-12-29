use std::collections::BTreeSet;

use anyhow::Result;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;
use serde_json::json;

use super::WebApi;
use crate::player::Entity;

pub const SMALL: u32 = 64;
pub const LARGE: u32 = 300;
const ITEMS_AT_ONCE: usize = 100;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Named {
    pub name: String,
    pub uri: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub uri: String,
    pub name: String,
    pub artists: Vec<Named>,
    pub album: Option<Named>,
    pub duration_ms: u64,
    pub cover: Option<String>,
    pub art: Option<String>,
    #[serde(default)]
    pub added: String,
}

pub trait Emptiness {
    fn is_empty(&self) -> bool;
}

impl Track {
    fn added(mut self, at: Option<String>) -> Self {
        self.added = at.and_then(|at| at.get(..10).map(str::to_owned)).unwrap_or_default();
        self
    }

    /// The same song, as the player tells about it.
    pub fn entity(&self) -> crate::player::Entity {
        use crate::player::{Cover, Decorations, Entity, EntityPlayback, Identity, Related, VisualIdentity};
        let related = |n: &Named| Related {
            entity: Some(Entity { uri: n.uri.clone(), decorations: Decorations { identity: Some(Identity { name: n.name.clone() }), ..Default::default() }, ..Default::default() }),
        };
        let covers = [("small", &self.cover), ("large", &self.art)];
        let cover: Vec<Cover> = covers.into_iter().filter_map(|(size, url)| Some(Cover { size: size.into(), url: url.clone()? })).collect();
        Entity {
            uri: self.uri.clone(),
            entity_type: "track".into(),
            decorations: Decorations {
                identity: Some(Identity { name: self.name.clone() }),
                visual_identity: (!cover.is_empty()).then_some(VisualIdentity { cover }),
                creators: self.artists.iter().map(related).collect(),
                parent: self.album.as_ref().map(|a| Box::new(related(a))),
                playback: Some(EntityPlayback { duration_ms: self.duration_ms as f64 }),
            },
        }
    }

    pub fn artist_line(&self) -> String {
        self.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
    }
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Card {
    pub uri: String,
    pub name: String,
    pub subtitle: String,
    pub image: Option<String>,
    pub thumb: Option<String>,
    pub round: bool,
    pub owner_id: Option<String>,
    pub public: Option<bool>,
    #[serde(default)]
    pub snapshot: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Header {
    pub uri: String,
    pub kind: String,
    pub title: String,
    pub meta: String,
    pub description: String,
    pub owner_id: Option<String>,
    pub image: Option<String>,
    pub round: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PageData {
    pub header: Header,
    pub tracks: Vec<Track>,
    pub shelves: Vec<(String, Vec<Card>)>,
    pub complete: bool,
}

impl Emptiness for PageData {
    fn is_empty(&self) -> bool {
        self.tracks.is_empty() && self.shelves.is_empty()
    }
}

impl PageData {
    pub fn has_track(&self, uri: &str) -> bool {
        self.tracks.iter().any(|t| t.uri == uri)
    }

    pub fn remove_track(&mut self, uri: &str) -> Option<(usize, Track)> {
        let at = self.tracks.iter().position(|t| t.uri == uri)?;
        let (track, before) = (self.tracks[at].clone(), self.tracks.len());
        self.tracks.retain(|t| t.uri != uri);
        self.recount(self.tracks.len() as i64 - before as i64);
        Some((at, track))
    }

    pub fn remove_rows(&mut self, rows: &BTreeSet<usize>) -> Vec<(usize, Track)> {
        let taken: Vec<_> = rows.iter().rev().filter(|&&i| i < self.tracks.len()).map(|&i| (i, self.tracks[i].clone())).collect();
        let mut at = 0;
        self.tracks.retain(|_| {
            at += 1;
            !rows.contains(&(at - 1))
        });
        self.recount(-(taken.len() as i64));
        taken
    }

    pub fn put_track(&mut self, at: usize, track: Track) {
        self.tracks.insert(at.min(self.tracks.len()), track);
        self.recount(1);
    }

    fn recount(&mut self, by: i64) {
        let parts = self.header.meta.split(" · ").map(|part| {
            let count = part.strip_suffix(" songs").or(part.strip_suffix(" song")).and_then(|n| n.parse::<u32>().ok());
            count.map_or(part.to_owned(), |n| songs(n.saturating_add_signed(by as i32)))
        });
        self.header.meta = parts.collect::<Vec<_>>().join(" · ");
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlaylistChanges {
    pub name: Option<String>,
    pub description: Option<String>,
    pub public: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Library {
    pub playlists: Vec<Card>,
    pub albums: Vec<Card>,
    pub artists: Vec<Card>,
    pub shows: Vec<Card>,
    pub audiobooks: Vec<Card>,
}

impl Emptiness for Library {
    fn is_empty(&self) -> bool {
        [&self.playlists, &self.albums, &self.artists, &self.shows, &self.audiobooks].iter().all(|list| list.is_empty())
    }
}

impl Emptiness for Home {
    fn is_empty(&self) -> bool {
        self.recent.is_empty() && self.top.is_empty()
    }
}

impl Emptiness for Profile {
    fn is_empty(&self) -> bool {
        self.artists.is_empty() && self.tracks.is_empty()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recent {
    pub context: Option<String>,
    pub track: Track,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Home {
    pub recent: Vec<Recent>,
    pub top: Vec<Track>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Profile {
    pub artists: Vec<Card>,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, Default)]
pub struct SearchResults {
    pub tracks: Vec<Track>,
    pub artists: Vec<Card>,
    pub albums: Vec<Card>,
    pub playlists: Vec<Card>,
    pub shows: Vec<Card>,
    pub audiobooks: Vec<Card>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Me {
    pub id: String,
    pub name: String,
    pub image: Option<String>,
    #[serde(default)]
    pub art: Option<String>,
}

#[derive(Deserialize, Default, Clone)]
struct Image {
    url: String,
    #[serde(default)]
    width: Option<u32>,
}

fn pick(images: &[Image], want: u32) -> Option<String> {
    let fitting = images.iter().filter(|i| i.width.is_some_and(|w| w >= want)).min_by_key(|i| i.width);
    fitting.or_else(|| images.first()).map(|i| i.url.clone())
}

#[derive(Deserialize)]
struct Paging<T> {
    #[serde(default = "Vec::new")]
    items: Vec<Option<T>>,
    #[serde(default)]
    next: Option<String>,
    #[serde(default)]
    total: u32,
}

#[derive(Deserialize, Default)]
struct RArtist {
    #[serde(default)]
    uri: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    images: Option<Vec<Image>>,
}

#[derive(Deserialize, Default)]
struct RAlbum {
    #[serde(default)]
    uri: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    images: Option<Vec<Image>>,
    #[serde(default)]
    artists: Vec<RArtist>,
    #[serde(default)]
    album_type: String,
    #[serde(default)]
    release_date: String,
    #[serde(default)]
    total_tracks: u32,
    #[serde(default)]
    tracks: Option<Paging<RTrack>>,
}

#[derive(Deserialize, Default)]
struct RShow {
    #[serde(default)]
    name: String,
    #[serde(default)]
    uri: String,
    #[serde(default)]
    publisher: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    images: Option<Vec<Image>>,
    #[serde(default)]
    episodes: Option<Paging<REpisode>>,
}

#[derive(Deserialize, Default)]
struct REpisode {
    #[serde(default)]
    uri: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    duration_ms: u64,
    #[serde(default)]
    release_date: String,
    #[serde(default)]
    images: Option<Vec<Image>>,
}

#[derive(Deserialize, Default)]
struct RNamed {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Default)]
struct RBook {
    #[serde(default)]
    uri: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    authors: Vec<RNamed>,
    #[serde(default)]
    images: Option<Vec<Image>>,
}

#[derive(Deserialize, Default)]
struct RSavedItem<T> {
    #[serde(default)]
    show: Option<T>,
    #[serde(default)]
    audiobook: Option<T>,
    #[serde(flatten)]
    direct: T,
}

impl<T> RSavedItem<T> {
    fn inner(self) -> T {
        self.show.or(self.audiobook).unwrap_or(self.direct)
    }
}

impl RShow {
    fn card(&self) -> Card {
        let images = self.images.as_deref().unwrap_or(&[]);
        Card {
            uri: self.uri.clone(),
            name: self.name.clone(),
            subtitle: if self.publisher.is_empty() { "Podcast".into() } else { format!("Podcast · {}", self.publisher) },
            image: pick(images, LARGE),
            thumb: pick(images, SMALL),
            ..Default::default()
        }
    }
}

impl RBook {
    fn card(&self) -> Card {
        let images = self.images.as_deref().unwrap_or(&[]);
        let by = self.authors.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
        Card {
            uri: self.uri.clone(),
            name: self.name.clone(),
            subtitle: if by.is_empty() { "Audiobook".into() } else { format!("Audiobook · {by}") },
            image: pick(images, LARGE),
            thumb: pick(images, SMALL),
            ..Default::default()
        }
    }
}

impl REpisode {
    fn lean(self, show: &Named) -> Option<Track> {
        if self.uri.is_empty() {
            return None;
        }
        let images = self.images.as_deref().unwrap_or(&[]);
        Some(Track {
            uri: self.uri,
            name: self.name,
            artists: vec![Named { name: self.release_date, uri: String::new() }],
            album: Some(show.clone()),
            duration_ms: self.duration_ms,
            cover: pick(images, SMALL),
            art: pick(images, LARGE),
            added: String::new(),
        })
    }
}

#[derive(Deserialize, Default)]
struct RTrack {
    #[serde(default)]
    uri: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    duration_ms: u64,
    #[serde(default)]
    artists: Vec<RArtist>,
    #[serde(default)]
    album: Option<RAlbum>,
    #[serde(default)]
    images: Option<Vec<Image>>,
    #[serde(default)]
    show: Option<RShow>,
}

#[derive(Deserialize)]
struct ROwner {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
}

#[derive(Deserialize)]
struct RPlaylist {
    #[serde(default)]
    uri: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    images: Option<Vec<Image>>,
    #[serde(default)]
    owner: Option<ROwner>,
    #[serde(default)]
    public: Option<bool>,
    #[serde(default)]
    snapshot_id: Option<String>,
}

#[derive(Deserialize)]
struct RFullPlaylist {
    #[serde(default)]
    uri: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    images: Option<Vec<Image>>,
    #[serde(default)]
    owner: Option<ROwner>,
    #[serde(default, alias = "tracks")]
    items: Option<Paging<RPlaylistItem>>,
}

#[derive(Deserialize)]
struct RPlaylistItem {
    #[serde(default)]
    added_at: Option<String>,
    #[serde(default)]
    item: Option<RTrack>,
    #[serde(default)]
    track: Option<RTrack>,
}

#[derive(Deserialize)]
struct RSaved {
    #[serde(default)]
    added_at: Option<String>,
    #[serde(default)]
    track: Option<RTrack>,
    #[serde(default)]
    album: Option<RAlbum>,
}

impl RTrack {
    fn lean(self, album_cover: Option<&str>) -> Option<Track> {
        if self.uri.is_empty() || self.uri.starts_with("spotify:local:") {
            return None;
        }
        let images = self.album.as_ref().and_then(|a| a.images.as_deref()).or(self.images.as_deref()).unwrap_or(&[]);
        let cover = pick(images, SMALL).or_else(|| album_cover.map(str::to_owned));
        let art = pick(images, LARGE);
        let album = match (self.album, self.show) {
            (Some(a), _) if !a.uri.is_empty() => Some(Named { name: a.name, uri: a.uri }),
            (_, Some(s)) => Some(Named { name: s.name, uri: s.uri }),
            _ => None,
        };
        Some(Track {
            uri: self.uri,
            name: self.name,
            artists: self.artists.into_iter().map(|a| Named { name: a.name, uri: a.uri }).collect(),
            album,
            duration_ms: self.duration_ms,
            cover,
            art,
            added: String::new(),
        })
    }
}

fn year(date: &str) -> &str {
    date.get(..4).unwrap_or(date)
}

fn songs(n: u32) -> String {
    if n == 1 { "1 song".into() } else { format!("{n} songs") }
}

impl RAlbum {
    fn card(&self) -> Card {
        let kind = match self.album_type.as_str() {
            "single" => "Single",
            "compilation" => "Compilation",
            _ => "Album",
        };
        let who = self.artists.first().map_or("", |a| a.name.as_str());
        let subtitle = match year(&self.release_date) {
            "" => format!("{kind} · {who}"),
            y => format!("{y} · {kind}"),
        };
        Card {
            uri: self.uri.clone(),
            name: self.name.clone(),
            subtitle,
            image: pick(self.images.as_deref().unwrap_or(&[]), LARGE),
            thumb: pick(self.images.as_deref().unwrap_or(&[]), SMALL),
            round: false,
            ..Default::default()
        }
    }
}

impl RArtist {
    fn card(&self) -> Card {
        Card {
            uri: self.uri.clone(),
            name: self.name.clone(),
            subtitle: "Artist".into(),
            image: pick(self.images.as_deref().unwrap_or(&[]), LARGE),
            thumb: pick(self.images.as_deref().unwrap_or(&[]), SMALL),
            round: true,
            ..Default::default()
        }
    }
}

impl RPlaylist {
    fn card(&self) -> Card {
        let owner = self.owner.as_ref().and_then(|o| o.display_name.clone()).unwrap_or_default();
        Card {
            uri: self.uri.clone(),
            name: self.name.clone(),
            subtitle: if owner.is_empty() { "Playlist".into() } else { format!("Playlist · {owner}") },
            image: pick(self.images.as_deref().unwrap_or(&[]), LARGE),
            thumb: pick(self.images.as_deref().unwrap_or(&[]), SMALL),
            round: false,
            owner_id: self.owner.as_ref().and_then(|o| o.id.clone()),
            public: self.public,
            snapshot: self.snapshot_id.clone(),
        }
    }
}

pub fn plain(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    [("&quot;", "\""), ("&#x27;", "'"), ("&#39;", "'"), ("&#x2F;", "/"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")]
        .iter()
        .fold(out, |s, (from, to)| s.replace(from, to))
        .trim()
        .to_owned()
}

const BLANK_DESCRIPTION: &str = "\u{200b}";

fn playlist_description(sent: &str) -> String {
    if sent == "null" || sent == BLANK_DESCRIPTION { String::new() } else { plain(sent) }
}

fn description_to_send(typed: &str) -> &str {
    if typed.is_empty() { BLANK_DESCRIPTION } else { typed }
}

fn items<T>(p: Option<Paging<T>>) -> (Vec<T>, Option<String>, u32) {
    match p {
        Some(p) => (p.items.into_iter().flatten().collect(), p.next, p.total),
        None => (Vec::new(), None, 0),
    }
}

fn playlist_tracks(list: Vec<RPlaylistItem>) -> Vec<Track> {
    list.into_iter().filter_map(|i| Some(i.item.or(i.track)?.lean(None)?.added(i.added_at))).collect()
}

fn top_tracks(p: Paging<RTrack>) -> Vec<Track> {
    items(Some(p)).0.into_iter().filter_map(|t| t.lean(None)).collect()
}

fn profile_data(artists: Paging<RArtist>, tracks: Paging<RTrack>) -> Profile {
    Profile { artists: items(Some(artists)).0.iter().map(RArtist::card).collect(), tracks: top_tracks(tracks) }
}

fn search_results(v: RSearch) -> SearchResults {
    SearchResults {
        tracks: items(v.tracks).0.into_iter().filter_map(|t| t.lean(None)).collect(),
        artists: items(v.artists).0.iter().map(RArtist::card).collect(),
        albums: items(v.albums).0.iter().map(RAlbum::card).collect(),
        playlists: items(v.playlists).0.iter().map(RPlaylist::card).collect(),
        shows: items(v.shows).0.iter().map(RShow::card).collect(),
        audiobooks: items(v.audiobooks).0.iter().map(RBook::card).collect(),
    }
}

#[derive(Deserialize)]
struct RSearch {
    #[serde(default)]
    tracks: Option<Paging<RTrack>>,
    #[serde(default)]
    artists: Option<Paging<RArtist>>,
    #[serde(default)]
    albums: Option<Paging<RAlbum>>,
    #[serde(default)]
    playlists: Option<Paging<RPlaylist>>,
    #[serde(default)]
    shows: Option<Paging<RShow>>,
    #[serde(default)]
    audiobooks: Option<Paging<RBook>>,
}

#[derive(Deserialize)]
struct RRecentItem {
    track: Option<RTrack>,
    #[serde(default)]
    context: Option<RContext>,
}

#[derive(Deserialize)]
struct RContext {
    #[serde(default)]
    uri: String,
}

#[derive(Deserialize)]
struct RRecent {
    #[serde(default)]
    items: Vec<RRecentItem>,
}

fn recent(v: RRecent) -> Vec<Recent> {
    v.items
        .into_iter()
        .filter_map(|i| {
            let track = i.track?.lean(None)?;
            Some(Recent { context: i.context.map(|c| c.uri).filter(|u| !u.is_empty()), track })
        })
        .collect()
}

#[derive(Deserialize)]
struct RFollowing {
    artists: Paging<RArtist>,
}

fn others_by(tracks: Vec<RTrack>, artist: &str, played: &str) -> Vec<String> {
    let by = |t: &RTrack| t.artists.iter().any(|a| a.uri == artist);
    tracks.into_iter().filter(|t| by(t) && !t.uri.is_empty() && t.uri != played).map(|t| t.uri).collect()
}

#[cfg(not(target_os = "android"))]
#[derive(Deserialize)]
struct RDevices {
    #[serde(default)]
    devices: Vec<RDevice>,
}

#[cfg(not(target_os = "android"))]
#[derive(Deserialize)]
struct RDevice {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    is_active: bool,
}

/// Another PC can run Rusty Player on the same account. Then only the active one is surely this one, and the player is woken up first.
#[cfg(not(target_os = "android"))]
fn own_device(devices: Vec<RDevice>) -> Option<String> {
    let mut own: Vec<_> = devices.into_iter().filter(|d| d.name == DEVICE_NAME && d.id.is_some()).collect();
    if own.len() > 1 {
        own.retain(|d| d.is_active);
    }
    own.pop()?.id
}

/// A phone has its own name, so it is not mixed up with a PC of the same person.
pub const DEVICE_NAME: &str = if crate::MOBILE { "Rusty Player phone" } else { "Rusty Player" };

impl WebApi {
    async fn all<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<T>> {
        let first: Paging<T> = self.get(path, query).await?;
        let (mut out, mut next, _) = items(Some(first));
        while let Some(url) = next.take() {
            let page: Paging<T> = self.get(&url, &[]).await?;
            let (more, n, _) = items(Some(page));
            out.extend(more);
            next = n;
        }
        Ok(out)
    }

    pub async fn me(&self) -> Result<Me> {
        #[derive(Deserialize)]
        struct R {
            id: String,
            #[serde(default)]
            display_name: Option<String>,
            #[serde(default)]
            images: Option<Vec<Image>>,
        }
        let r: R = self.get("/me", &[]).await?;
        let images = r.images.as_deref().unwrap_or(&[]);
        Ok(Me {
            name: r.display_name.unwrap_or_else(|| r.id.clone()),
            id: r.id,
            image: pick(images, SMALL),
            art: pick(images, LARGE),
        })
    }

    pub async fn library(&self) -> Result<Library> {
        let playlists: Vec<RPlaylist> = self.all("/me/playlists", &[("limit", "50")]).await?;
        let albums: Vec<RSaved> = self.all("/me/albums", &[("limit", "50")]).await?;
        let mut artists = Vec::new();
        let first: RFollowing = self.get("/me/following", &[("type", "artist"), ("limit", "50")]).await?;
        let (list, mut next, _) = items(Some(first.artists));
        artists.extend(list);
        while let Some(url) = next.take() {
            let page: RFollowing = self.get(&url, &[]).await?;
            let (list, n, _) = items(Some(page.artists));
            artists.extend(list);
            next = n;
        }
        let shows: Vec<RSavedItem<RShow>> = self.all("/me/shows", &[("limit", "50")]).await.unwrap_or_default();
        let books: Vec<RSavedItem<RBook>> = self.all("/me/audiobooks", &[("limit", "50")]).await.unwrap_or_default();
        Ok(Library {
            playlists: playlists.iter().map(RPlaylist::card).collect(),
            albums: albums.into_iter().filter_map(|s| s.album).map(|a| a.card()).collect(),
            artists: artists.iter().map(RArtist::card).collect(),
            shows: shows.into_iter().map(RSavedItem::inner).map(|s| s.card()).filter(|c| !c.uri.is_empty()).collect(),
            audiobooks: books.into_iter().map(RSavedItem::inner).map(|b| b.card()).filter(|c| !c.uri.is_empty()).collect(),
        })
    }

    pub async fn playlist(&self, id: &str, mut sink: impl FnMut(PageData)) -> Result<()> {
        let p: RFullPlaylist = self.get(&format!("/playlists/{id}"), &[]).await?;
        let owner_id = p.owner.as_ref().and_then(|o| o.id.clone());
        let owner = p.owner.and_then(|o| o.display_name).unwrap_or_default();
        let (list, mut next, total) = items(p.items);
        let mut page = PageData {
            header: Header {
                uri: p.uri,
                kind: "Playlist".into(),
                title: p.name,
                meta: if owner.is_empty() { songs(total) } else { format!("{owner} · {}", songs(total)) },
                description: p.description.as_deref().map(playlist_description).unwrap_or_default(),
                owner_id,
                image: pick(p.images.as_deref().unwrap_or(&[]), LARGE),
                round: false,
            },
            tracks: playlist_tracks(list),
            ..Default::default()
        };
        while let Some(url) = next.take() {
            sink(page.clone());
            let more: Paging<RPlaylistItem> = self.get(&url, &[]).await?;
            let (list, n, _) = items(Some(more));
            page.tracks.extend(playlist_tracks(list));
            next = n;
        }
        page.complete = true;
        sink(page);
        Ok(())
    }

    pub async fn album(&self, id: &str, mut sink: impl FnMut(PageData)) -> Result<()> {
        let a: RAlbum = self.get(&format!("/albums/{id}"), &[]).await?;
        let card = a.card();
        let who = a.artists.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
        let small = pick(a.images.as_deref().unwrap_or(&[]), SMALL);
        let album_named = Named { name: a.name.clone(), uri: a.uri.clone() };
        let fill = |list: Vec<RTrack>| -> Vec<Track> {
            list.into_iter()
                .filter_map(|t| t.lean(small.as_deref()))
                .map(|mut t| {
                    t.album.get_or_insert_with(|| album_named.clone());
                    t
                })
                .collect()
        };
        let (list, mut next, _) = items(a.tracks);
        let mut page = PageData {
            header: Header {
                uri: a.uri.clone(),
                kind: if a.album_type == "single" { "Single" } else { "Album" }.into(),
                title: a.name.clone(),
                meta: [who.as_str(), year(&a.release_date), &songs(a.total_tracks)]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" · "),
                image: card.image,
                round: false,
                ..Default::default()
            },
            tracks: fill(list),
            ..Default::default()
        };
        while let Some(url) = next.take() {
            sink(page.clone());
            let more: Paging<RTrack> = self.get(&url, &[]).await?;
            let (list, n, _) = items(Some(more));
            page.tracks.extend(fill(list));
            next = n;
        }
        page.complete = true;
        sink(page);
        Ok(())
    }

    pub async fn liked(&self, mut sink: impl FnMut(PageData)) -> Result<()> {
        let first: Paging<RSaved> = self.get("/me/tracks", &[("limit", "50")]).await?;
        let lean = |list: Vec<RSaved>| -> Vec<Track> {
            list.into_iter().filter_map(|s| Some(s.track?.lean(None)?.added(s.added_at))).collect()
        };
        let (list, mut next, total) = items(Some(first));
        let mut page = PageData {
            header: Header {
                uri: format!("spotify:user:{}:collection", self.me().await?.id),
                kind: "Playlist".into(),
                title: "Liked Songs".into(),
                meta: songs(total),
                ..Default::default()
            },
            tracks: lean(list),
            ..Default::default()
        };
        while let Some(url) = next.take() {
            sink(page.clone());
            let more: Paging<RSaved> = self.get(&url, &[]).await?;
            let (list, n, _) = items(Some(more));
            page.tracks.extend(lean(list));
            next = n;
        }
        page.complete = true;
        sink(page);
        Ok(())
    }

    pub async fn show(&self, id: &str, mut sink: impl FnMut(PageData)) -> Result<()> {
        let s: RShow = self.get(&format!("/shows/{id}"), &[]).await?;
        let card = s.card();
        let named = Named { name: s.name.clone(), uri: s.uri.clone() };
        let (list, mut next, total) = items(s.episodes);
        let lean = |list: Vec<REpisode>| list.into_iter().filter_map(|e| e.lean(&named)).collect::<Vec<_>>();
        let mut page = PageData {
            header: Header {
                uri: s.uri.clone(),
                kind: "Podcast".into(),
                title: s.name.clone(),
                meta: [s.publisher.clone(), format!("{total} episodes")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "),
                description: plain(&s.description),
                image: card.image,
                ..Default::default()
            },
            tracks: lean(list),
            ..Default::default()
        };
        while let Some(url) = next.take() {
            sink(page.clone());
            let more: Paging<REpisode> = self.get(&url, &[]).await?;
            let (list, n, _) = items(Some(more));
            page.tracks.extend(lean(list));
            next = n;
        }
        page.complete = true;
        sink(page);
        Ok(())
    }

    pub async fn artist(&self, id: &str) -> Result<PageData> {
        let a: RArtist = self.get(&format!("/artists/{id}"), &[]).await?;
        let path = format!("/artists/{id}/albums");
        let mut shelves = Vec::new();
        for (group, title) in [("album", "Albums"), ("single", "Singles and EPs"), ("compilation", "Compilations"), ("appears_on", "Appears On")] {
            let query = [("include_groups", group), ("limit", "10")];
            let list: Vec<RAlbum> = if group == "appears_on" {
                items(Some(self.get::<Paging<RAlbum>>(&path, &query).await?)).0
            } else {
                self.all(&path, &query).await?
            };
            if !list.is_empty() {
                shelves.push((title.to_owned(), list.iter().map(RAlbum::card).collect()));
            }
        }
        let card = a.card();
        Ok(PageData {
            header: Header { uri: a.uri, kind: "Artist".into(), title: a.name, image: card.image, round: true, ..Default::default() },
            shelves,
            complete: true,
            ..Default::default()
        })
    }

    pub async fn home(&self) -> Result<Home> {
        let r: RRecent = self.get("/me/player/recently-played", &[("limit", "50")]).await?;
        let top = self.top("tracks", "10").await.map(top_tracks).unwrap_or_default();
        Ok(Home { recent: recent(r), top })
    }

    pub async fn profile(&self) -> Result<Profile> {
        let artists = self.top("artists", "10").await?;
        Ok(profile_data(artists, self.top("tracks", "20").await?))
    }

    async fn top<T: DeserializeOwned>(&self, kind: &str, limit: &str) -> Result<Paging<T>> {
        self.get(&format!("/me/top/{kind}"), &[("limit", limit), ("time_range", "short_term")]).await
    }

    pub async fn search(&self, q: &str) -> Result<SearchResults> {
        let types = "track,artist,album,playlist,show,audiobook";
        let v: RSearch = self.get("/search", &[("q", q), ("type", types), ("limit", "10")]).await?;
        Ok(search_results(v))
    }

    async fn found_by(&self, artist: &str) -> Result<Vec<RTrack>> {
        let q = format!("artist:\"{}\"", artist.replace('"', ""));
        let v: RSearch = self.get("/search", &[("q", q.as_str()), ("type", "track"), ("limit", "10")]).await?;
        Ok(items(v.tracks).0)
    }

    /// Songs by an artist, without the one that just played.
    pub async fn more_by(&self, artist: &Entity, played: &str) -> Result<Vec<String>> {
        Ok(others_by(self.found_by(artist.name()).await?, &artist.uri, played))
    }

    /// The best known songs of an artist.
    pub async fn songs_by(&self, artist: &str) -> Result<Vec<Track>> {
        let found = self.found_by(artist).await?.into_iter().filter_map(|t| t.lean(None)).collect();
        Ok(crate::drift::by_artist(artist, found))
    }

    async fn device(&self) -> Result<String> {
        #[cfg(target_os = "android")]
        return crate::web_player::device().ok_or_else(|| super::NotListed.into());
        #[cfg(not(target_os = "android"))]
        self.find_device().await
    }

    #[cfg(not(target_os = "android"))]
    async fn find_device(&self) -> Result<String> {
        if let Some(id) = self.device.lock().expect("device lock").clone() {
            return Ok(id);
        }
        let d: RDevices = self.get("/me/player/devices", &[]).await?;
        let own = own_device(d.devices);
        let id = own.ok_or(super::NotListed)?;
        *self.device.lock().expect("device lock") = Some(id.clone());
        Ok(id)
    }

    pub async fn wake_here(&self) -> Result<()> {
        let id = self.device().await?;
        self.transfer(&id).await
    }

    pub async fn play(&self, body: &serde_json::Value, here: bool) -> Result<()> {
        let device = if here { Some(self.device().await?) } else { None };
        let query: Vec<(&str, &str)> = device.as_deref().map(|d| ("device_id", d)).into_iter().collect();
        let res = self.call(Method::PUT, "/me/player/play", &query, Some(body)).await;
        if res.is_err() {
            *self.device.lock().expect("device lock") = None;
        }
        res.map(drop)
    }

    pub async fn create_playlist(&self, name: &str) -> Result<String> {
        #[derive(Deserialize)]
        struct R {
            uri: String,
        }
        let body = json!({ "name": name, "public": false });
        let res = self.call(Method::POST, "/me/playlists", &[], Some(&body)).await?;
        Ok(res.json::<R>().await?.uri)
    }

    pub async fn update_playlist(&self, playlist_id: &str, changes: &PlaylistChanges) -> Result<()> {
        let mut body = serde_json::Map::new();
        if let Some(n) = &changes.name {
            body.insert("name".into(), n.clone().into());
        }
        if let Some(d) = &changes.description {
            body.insert("description".into(), description_to_send(d).into());
        }
        if let Some(p) = changes.public {
            body.insert("public".into(), p.into());
        }
        self.call(Method::PUT, &format!("/playlists/{playlist_id}"), &[], Some(&body.into())).await?;
        Ok(())
    }

    pub async fn playlist_uris(&self, id: &str) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Item {
            #[serde(default)]
            item: Option<Uri>,
        }
        #[derive(Deserialize)]
        struct Uri {
            #[serde(default)]
            uri: String,
        }
        let path = format!("/playlists/{id}/items");
        let items: Vec<Item> = self.all(&path, &[("fields", "items(item(uri)),next"), ("limit", "50")]).await?;
        Ok(items.into_iter().filter_map(|i| i.item).map(|u| u.uri).filter(|u| !u.is_empty()).collect())
    }

    pub async fn add_to_playlist(&self, playlist_id: &str, uris: &[String]) -> Result<()> {
        for part in uris.chunks(ITEMS_AT_ONCE) {
            let body = json!({ "uris": part });
            self.call(Method::POST, &format!("/playlists/{playlist_id}/items"), &[], Some(&body)).await?;
        }
        Ok(())
    }

    pub async fn put_in_playlist(&self, playlist_id: &str, uri: &str, at: usize) -> Result<()> {
        let body = json!({ "uris": [uri] });
        self.call(Method::POST, &format!("/playlists/{playlist_id}/items"), &[("position", &at.to_string())], Some(&body)).await?;
        Ok(())
    }

    pub async fn remove_from_playlist(&self, playlist_id: &str, uris: &[String]) -> Result<()> {
        for part in uris.chunks(ITEMS_AT_ONCE) {
            let items: Vec<_> = part.iter().map(|u| json!({ "uri": u })).collect();
            let body = json!({ "items": items });
            self.call(Method::DELETE, &format!("/playlists/{playlist_id}/items"), &[], Some(&body)).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_pcs_with_the_same_name_are_told_apart() {
        let device = |id: &str, name: &str, is_active| RDevice { id: Some(id.into()), name: name.into(), is_active };
        assert_eq!(own_device(vec![device("p", "Phone", true), device("a", DEVICE_NAME, false)]).as_deref(), Some("a"));
        assert_eq!(own_device(vec![device("a", DEVICE_NAME, false), device("b", DEVICE_NAME, true)]).as_deref(), Some("b"));
        assert_eq!(own_device(vec![device("a", DEVICE_NAME, false), device("b", DEVICE_NAME, false)]), None, "it asks the player to wake up first");
        assert_eq!(own_device(vec![device("p", "Phone", true)]), None);
    }

    #[test]
    fn only_other_songs_by_the_artist_go_on() {
        let v: RSearch = serde_json::from_str(
            r#"{"tracks":{"items":[
              {"uri":"t:old","artists":[{"uri":"a:1"}]},
              {"uri":"t:cover","artists":[{"uri":"a:2"}]},
              {"uri":"t:new","artists":[{"uri":"a:2"},{"uri":"a:1"}]}
            ]}}"#,
        )
        .unwrap();
        assert_eq!(others_by(items(v.tracks).0, "a:1", "t:old"), ["t:new"]);
    }

    #[test]
    fn songs_remember_the_day_they_were_added() {
        let v: Paging<RPlaylistItem> = serde_json::from_str(
            r#"{"items":[
              {"added_at":"2026-09-01T10:20:30Z","item":{"uri":"spotify:track:a","name":"A"}},
              {"added_at":null,"item":{"uri":"spotify:track:b","name":"B"}},
              {"item":{"uri":"spotify:track:c","name":"C"}}
            ]}"#,
        )
        .unwrap();
        let days: Vec<String> = playlist_tracks(items(Some(v)).0).into_iter().map(|t| t.added).collect();
        assert_eq!(days, ["2026-09-01", "", ""]);
        let old: Track = serde_json::from_str(r#"{"uri":"u","name":"n","artists":[],"album":null,"duration_ms":1,"cover":null,"art":null}"#).unwrap();
        assert_eq!(old.added, "");
    }

    #[test]
    fn empty_answers_are_told_apart_from_full_ones() {
        let song = Track { uri: "u".into(), ..Default::default() };
        assert!(PageData::default().is_empty());
        assert!(!PageData { tracks: vec![song.clone()], ..Default::default() }.is_empty());
        assert!(Library::default().is_empty());
        assert!(!Library { artists: vec![Card::default()], ..Default::default() }.is_empty());
        assert!(Home::default().is_empty());
        assert!(!Home { top: vec![song.clone()], ..Default::default() }.is_empty());
        assert!(Profile::default().is_empty());
        assert!(!Profile { tracks: vec![song], ..Default::default() }.is_empty());
    }

    #[test]
    fn playlist_items_use_item_skip_null_and_local() {
        let v: Paging<RPlaylistItem> = serde_json::from_str(
            r#"{"total":4,"next":null,"items":[
              {"is_local":false,"item":{"uri":"spotify:track:a","name":"A","duration_ms":1000,
                "artists":[{"name":"X","uri":"spotify:artist:x"}],
                "album":{"uri":"spotify:album:b","name":"B","images":[{"url":"big","width":640},{"url":"mid","width":300},{"url":"small","width":64}]}}},
              {"is_local":false,"item":null},
              {"is_local":true,"item":{"uri":"spotify:local:::x:1","name":"L"}},
              {"is_local":false,"track":{"uri":"spotify:track:c","name":"C"}}
            ]}"#,
        )
        .unwrap();
        let (list, _, total) = items(Some(v));
        let t = playlist_tracks(list);
        assert_eq!(total, 4);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].cover.as_deref(), Some("small"));
        assert_eq!(t[0].album.as_ref().unwrap().name, "B");
        assert_eq!(t[0].artist_line(), "X");
        assert_eq!(t[1].uri, "spotify:track:c");
    }

    #[test]
    fn saved_shows_and_books_parse_wrapped_or_direct() {
        let shows: Paging<RSavedItem<RShow>> = serde_json::from_str(
            r#"{"items":[{"added_at":"x","show":{"uri":"spotify:show:s","name":"S","publisher":"P"}}]}"#,
        )
        .unwrap();
        let books: Paging<RSavedItem<RBook>> = serde_json::from_str(
            r#"{"items":[{"uri":"spotify:audiobook:b","name":"B","authors":[{"name":"A"}]}]}"#,
        )
        .unwrap();
        let s = items(Some(shows)).0.into_iter().map(RSavedItem::inner).next().unwrap().card();
        let b = items(Some(books)).0.into_iter().map(RSavedItem::inner).next().unwrap().card();
        assert_eq!((s.uri.as_str(), s.subtitle.as_str()), ("spotify:show:s", "Podcast · P"));
        assert_eq!((b.uri.as_str(), b.subtitle.as_str()), ("spotify:audiobook:b", "Audiobook · A"));
    }

    #[test]
    fn plain_strips_tags_and_entities() {
        assert_eq!(
            plain(r#" Best of <a href="spotify:artist:x">X</a> &amp; Y&#x27;s &quot;hits&quot; "#),
            r#"Best of X & Y's "hits""#
        );
        assert_eq!(plain("&amp;lt;"), "&lt;");
    }

    #[test]
    fn a_playlist_without_a_description_shows_none() {
        assert_eq!(playlist_description("null"), "");
        assert_eq!(playlist_description(""), "");
        assert_eq!(playlist_description("null &amp; void"), "null & void");
    }

    #[test]
    fn a_cleared_description_is_sent_as_text_spotify_keeps() {
        assert!(!description_to_send("").is_empty());
        assert_eq!(playlist_description(description_to_send("")), "");
        assert_eq!(description_to_send("a"), "a");
    }

    #[test]
    fn pick_prefers_smallest_that_fits() {
        let imgs = vec![
            Image { url: "640".into(), width: Some(640) },
            Image { url: "300".into(), width: Some(300) },
            Image { url: "64".into(), width: Some(64) },
        ];
        assert_eq!(pick(&imgs, 64).as_deref(), Some("64"));
        assert_eq!(pick(&imgs, 200).as_deref(), Some("300"));
        assert_eq!(pick(&imgs, 900).as_deref(), Some("640"));
        assert_eq!(pick(&[Image { url: "x".into(), width: None }], 64).as_deref(), Some("x"));
        assert_eq!(pick(&[], 64), None);
    }

    #[test]
    fn profile_data_keeps_round_artists_and_playable_songs() {
        let artists: Paging<RArtist> = serde_json::from_str(
            r#"{"items":[{"uri":"spotify:artist:a","name":"Vela North",
                "images":[{"url":"big","width":640},{"url":"mid","width":320},{"url":"tiny","width":64}]},null]}"#,
        )
        .unwrap();
        let tracks: Paging<RTrack> = serde_json::from_str(
            r#"{"items":[{"uri":"spotify:track:t","name":"Salt Road","duration_ms":61000,
                "artists":[{"name":"Vela North","uri":"spotify:artist:a"}]},
                {"uri":"spotify:local:::x:1","name":"L"}]}"#,
        )
        .unwrap();
        let p = profile_data(artists, tracks);
        assert_eq!(p.artists.len(), 1);
        assert_eq!((p.artists[0].image.as_deref(), p.artists[0].round, p.artists[0].subtitle.as_str()), (Some("mid"), true, "Artist"));
        assert_eq!(p.tracks.len(), 1);
        assert_eq!((p.tracks[0].artist_line().as_str(), p.tracks[0].duration_ms), ("Vela North", 61000));
    }

    #[test]
    fn a_saved_profile_without_a_large_picture_still_loads() {
        let me: Me = serde_json::from_str(r#"{"id":"u","name":"N","image":"s"}"#).unwrap();
        assert_eq!((me.image.as_deref(), me.art), (Some("s"), None));
    }

    #[test]
    fn search_and_recent_parse() {
        let s: RSearch = serde_json::from_str(
            r#"{"tracks":{"items":[{"uri":"spotify:track:t","name":"T"}]},
                "artists":{"items":[{"uri":"spotify:artist:a","name":"A","images":[]}]},
                "albums":{"items":[{"uri":"spotify:album:b","name":"B","album_type":"single","release_date":"2024-03-01","artists":[{"name":"A"}]}]},
                "playlists":{"items":[null,{"uri":"spotify:playlist:p","name":"P","owner":{"display_name":"me"},"items":{"total":3}}]}}"#,
        )
        .unwrap();
        let r = search_results(s);
        assert_eq!(r.tracks.len(), 1);
        assert!(r.artists[0].round);
        assert_eq!(r.albums[0].subtitle, "2024 · Single");
        assert_eq!(r.playlists.len(), 1);
        assert_eq!(r.playlists[0].subtitle, "Playlist · me");

        let rr: RRecent = serde_json::from_str(
            r#"{"items":[{"track":{"uri":"spotify:track:t","name":"T"},"context":{"uri":"spotify:playlist:p","type":"playlist"}},
                         {"track":{"uri":"spotify:track:u","name":"U"},"context":null}]}"#,
        )
        .unwrap();
        let v = recent(rr);
        assert_eq!(v[0].context.as_deref(), Some("spotify:playlist:p"));
        assert_eq!(v[1].context, None);
    }
}
