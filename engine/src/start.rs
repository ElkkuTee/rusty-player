//! Starts songs one at a time. The newest click wins, and a refused list is sent in another way before the song plays alone.
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::backend::Msg;
use crate::player::Command;
use crate::player::soloist::Control;
use crate::web_api::{ApiError, NotListed, WebApi};

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// The player on a phone may have to connect first, which takes a second or two.
pub const PHONE_WAITS: [Duration; 9] = [ms(500), ms(500), ms(600), ms(700), ms(800), ms(1000), ms(1500), ms(2000), ms(2500)];
const WAITS: &[Duration] = if crate::MOBILE { &PHONE_WAITS } else { &[ms(300), ms(900), ms(2000)] };
const GIVE_UP: Duration = Duration::from_secs(12);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Order {
    pub id: u64,
    pub context: Option<String>,
    pub uris: Vec<String>,
    pub track: String,
    pub here: bool,
    /// The songs go in the app's own order, so Spotify gets them as they are and not the list they come from.
    pub mixed: bool,
}

impl Order {
    /// Spotify plays from albums, artists, playlists and shows. Liked Songs has to go as a list, and an artist can't start at a song.
    fn context(&self) -> Option<&str> {
        let context = self.context.as_deref().filter(|_| !self.mixed)?;
        let starts_at_a_song = !context.contains(":artist:");
        (!context.ends_with(":collection") && (self.track.is_empty() || starts_at_a_song)).then_some(context)
    }

    fn list(&self) -> Vec<&str> {
        match self.uris.is_empty() {
            true => Some(self.track.as_str()).filter(|t| !t.is_empty()).into_iter().collect(),
            false => self.uris.iter().map(String::as_str).collect(),
        }
    }

    fn bodies(&self) -> Vec<Value> {
        let context = self.context().map(|c| match self.track.as_str() {
            "" => json!({ "context_uri": c }),
            track => json!({ "context_uri": c, "offset": { "uri": track } }),
        });
        let list = self.list();
        let at = list.iter().position(|u| *u == self.track).unwrap_or(0);
        let listed = (!list.is_empty()).then(|| json!({ "uris": list, "offset": { "position": at } }));
        context.into_iter().chain(listed).collect()
    }

    fn alone(&self) -> Option<String> {
        let first = || self.context().map(str::to_owned).or_else(|| self.uris.first().cloned());
        if self.track.is_empty() { first() } else { Some(self.track.clone()) }
    }

    fn loses_its_list(&self) -> bool {
        !self.track.is_empty() && (self.context.is_some() || self.uris.len() > 1)
    }
}

#[derive(Debug, PartialEq)]
pub enum No {
    Device,
    List,
    Unsure,
    Busy(String),
}

impl No {
    fn of(e: &anyhow::Error) -> Self {
        if e.is::<NotListed>() {
            return No::Device;
        }
        if e.is::<reqwest::Error>() {
            return No::Unsure;
        }
        match e.downcast_ref::<ApiError>() {
            Some(a) if a.status.is_server_error() => No::Unsure,
            Some(a) if a.status == reqwest::StatusCode::NOT_FOUND && a.said.to_lowercase().contains("device") => No::Device,
            Some(a) if a.status != reqwest::StatusCode::UNAUTHORIZED => No::List,
            _ => No::Busy(e.to_string()),
        }
    }

    fn why(&self) -> &str {
        match self {
            #[cfg(target_os = "android")]
            No::Device => crate::web_player::trouble(),
            #[cfg(not(target_os = "android"))]
            No::Device => "Spotify can't see the player yet",
            No::List => "Spotify did not accept the list",
            No::Unsure => "Spotify did not answer",
            No::Busy(why) => why,
        }
    }
}

pub trait Door: Send + Sync {
    fn play(&self, body: &Value, here: bool) -> impl Future<Output = Result<(), No>> + Send;
    fn wake(&self) -> impl Future<Output = ()> + Send;
}

pub struct Spotify {
    pub api: WebApi,
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub player: async_channel::Sender<Control>,
}

impl Door for Spotify {
    async fn play(&self, body: &Value, here: bool) -> Result<(), No> {
        self.api.play(body, here).await.map_err(|e| {
            eprintln!("play refused: {e:?}");
            No::of(&e)
        })
    }

    async fn wake(&self) {
        #[cfg(target_os = "android")]
        crate::web_player::start();
        #[cfg(not(target_os = "android"))]
        let _ = self.player.send(Control::Send(Command::Activate)).await;
    }
}

#[derive(Debug, PartialEq)]
enum Ended {
    Started,
    Newer(Order),
    Failed(No),
}

async fn start(door: &impl Door, order: &Order, orders: &async_channel::Receiver<Order>) -> Ended {
    let (began, mut tries, mut last) = (Instant::now(), 0, No::List);
    for body in order.bodies() {
        loop {
            match door.play(&body, order.here).await {
                Ok(()) => return Ended::Started,
                Err(No::List) => {
                    last = No::List;
                    break;
                }
                Err(busy @ No::Busy(_)) => return Ended::Failed(busy),
                Err(no) => {
                    let Some(&wait) = WAITS.get(tries).filter(|_| began.elapsed() < GIVE_UP) else { return Ended::Failed(no) };
                    tries += 1;
                    if order.here && no == No::Device {
                        door.wake().await;
                    }
                    tokio::select! {
                        newer = orders.recv() => if let Ok(newer) = newer { return Ended::Newer(newer) },
                        _ = tokio::time::sleep(wait) => {}
                    }
                }
            }
        }
    }
    Ended::Failed(last)
}

pub async fn run(door: impl Door, orders: async_channel::Receiver<Order>, player: async_channel::Sender<Control>, out: async_channel::Sender<Msg>) {
    let mut next = None;
    loop {
        let mut order = match next.take() {
            Some(order) => order,
            None => match orders.recv().await {
                Ok(order) => order,
                Err(_) => return,
            },
        };
        while let Ok(newer) = orders.try_recv() {
            order = newer;
        }
        match start(&door, &order, &orders).await {
            Ended::Newer(newer) => next = Some(newer),
            Ended::Started => {
                let _ = out.send(Msg::Started(order.id)).await;
            }
            Ended::Failed(_) if !orders.is_empty() => {}
            Ended::Failed(no) => {
                let mut text = None;
                if !order.here {
                    text = Some(format!("The other device did not start it: {}", no.why()));
                } else if crate::MOBILE {
                    text = Some(format!("The song did not start. {}", no.why()));
                } else {
                    if let Some(uri) = order.alone() {
                        let _ = player.send(Control::Send(Command::Play { uri: Some(uri) })).await;
                    }
                    if order.loses_its_list() {
                        text = Some(format!("Only this song plays, without its list. {}", no.why()));
                    }
                }
                let _ = out.send(Msg::NotStarted(order.id, text)).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        answers: Mutex<Vec<Result<(), No>>>,
        asked: Mutex<Vec<String>>,
        slow: Duration,
    }

    impl Door for std::sync::Arc<Fake> {
        async fn play(&self, body: &Value, _: bool) -> Result<(), No> {
            self.asked.lock().unwrap().push(body.to_string());
            tokio::time::sleep(self.slow).await;
            let mut answers = self.answers.lock().unwrap();
            if answers.is_empty() { Ok(()) } else { answers.remove(0) }
        }

        async fn wake(&self) {
            self.asked.lock().unwrap().push("wake".into());
        }
    }

    fn order(id: u64, context: &str, track: &str) -> Order {
        Order { id, context: Some(context.into()), uris: vec!["t:x".into(), track.into(), "t:y".into()], track: track.into(), here: true, mixed: false }
    }

    /// Gives what was asked of Spotify, what the player was told and what the app was told.
    fn play(answers: Vec<Result<(), No>>, orders: Vec<(u64, Order)>) -> (Vec<String>, Vec<Command>, Vec<(u64, Option<String>)>) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let fake = std::sync::Arc::new(Fake { answers: Mutex::new(answers), asked: Mutex::default(), slow: Duration::from_millis(40) });
            let ((tx, rx), (ctl, told), (out, news)) = (async_channel::unbounded(), async_channel::unbounded(), async_channel::unbounded());
            let send = async {
                for (wait, order) in orders {
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                    tx.send(order).await.unwrap();
                }
                drop(tx);
            };
            tokio::join!(run(fake.clone(), rx, ctl, out), send);
            let told = std::iter::from_fn(|| told.try_recv().ok()).filter_map(|c| if let Control::Send(c) = c { Some(c) } else { None }).collect();
            let news = std::iter::from_fn(|| news.try_recv().ok())
                .filter_map(|m| match m {
                    Msg::Started(id) => Some((id, None)),
                    Msg::NotStarted(id, text) => Some((id, Some(text.unwrap_or_default()))),
                    _ => None,
                })
                .collect();
            let asked = fake.asked.lock().unwrap().clone();
            (asked, told, news)
        })
    }

    #[test]
    fn a_list_goes_in_a_way_spotify_takes() {
        let playlist = order(1, "spotify:playlist:p", "t:a").bodies();
        assert_eq!(playlist, [json!({"context_uri":"spotify:playlist:p","offset":{"uri":"t:a"}}), json!({"uris":["t:x","t:a","t:y"],"offset":{"position":1}})]);
        let liked = order(1, "spotify:user:me:collection", "t:a").bodies();
        assert_eq!(liked, [json!({"uris":["t:x","t:a","t:y"],"offset":{"position":1}})]);
        let whole = Order { context: Some("spotify:artist:a".into()), ..Default::default() };
        assert_eq!(whole.bodies(), [json!({"context_uri":"spotify:artist:a"})]);
        assert_eq!(order(1, "spotify:artist:a", "t:a").bodies().len(), 1, "an artist can't start at a song");
        let lone = Order { track: "t:a".into(), ..Default::default() };
        assert_eq!(lone.bodies(), [json!({"uris":["t:a"],"offset":{"position":0}})]);
    }

    #[test]
    fn a_refused_playlist_goes_as_its_songs() {
        let (asked, told, news) = play(vec![Err(No::List)], vec![(0, order(7, "spotify:playlist:p", "t:a"))]);
        assert!(asked.len() == 2 && asked[1].contains("uris"), "{asked:?}");
        assert!(told.is_empty());
        assert_eq!(news, [(7, None)]);
    }

    #[test]
    fn a_player_spotify_does_not_see_is_woken_up_and_tried_again() {
        let (asked, told, news) = play(vec![Err(No::Device), Err(No::Unsure)], vec![(0, order(1, "spotify:playlist:p", "t:a"))]);
        assert_eq!(asked.iter().filter(|a| *a == "wake").count(), 1);
        assert_eq!((asked.len(), told.len()), (4, 0));
        assert_eq!(news, [(1, None)]);
    }

    #[test]
    fn a_song_plays_alone_only_when_nothing_else_works() {
        let limit = || No::Busy("Spotify limit reached".into());
        let (_, told, news) = play(vec![Err(limit())], vec![(0, order(1, "spotify:playlist:p", "t:a"))]);
        assert_eq!(told, [Command::Play { uri: Some("t:a".into()) }]);
        assert!(news[0].1.as_ref().unwrap().contains("Spotify limit reached"));
        let away = Order { here: false, ..order(1, "spotify:playlist:p", "t:a") };
        let (_, told, news) = play(vec![Err(limit())], vec![(0, away)]);
        assert!(told.is_empty(), "a song for the phone never starts on this PC");
        assert!(news[0].1.as_ref().unwrap().contains("other device"));
    }

    #[test]
    fn the_newest_click_wins_over_one_that_is_still_failing() {
        let busy = vec![Err(No::Device), Ok(())];
        let (asked, told, news) = play(busy, vec![(0, order(1, "spotify:playlist:p", "t:a")), (100, order(2, "spotify:playlist:p", "t:b"))]);
        assert!(told.is_empty(), "the old song never plays");
        assert_eq!(news, [(2, None)]);
        assert!(asked.last().unwrap().contains("t:b"));
        let (_, told, news) = play(vec![Err(No::Busy("no".into()))], vec![(0, order(1, "spotify:playlist:p", "t:a")), (10, order(2, "spotify:playlist:p", "t:b"))]);
        assert!(told.is_empty(), "a late failure does not bring the old song back");
        assert_eq!(news, [(2, None)]);
    }

    #[test]
    fn refusals_are_told_apart() {
        let api = |status: u16, said: &str| No::of(&anyhow::Error::new(ApiError { what: "PUT".into(), status: reqwest::StatusCode::from_u16(status).unwrap(), said: said.into() }));
        assert_eq!(api(404, "Device not found"), No::Device);
        assert_eq!(api(404, "Not found."), No::List);
        assert_eq!((api(400, ""), api(502, ""), api(403, "")), (No::List, No::Unsure, No::List));
        assert_eq!(No::of(&NotListed.into()), No::Device);
        assert_eq!(No::of(&anyhow::anyhow!("signed out")), No::Busy("signed out".into()));
    }
}
