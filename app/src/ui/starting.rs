use std::time::{Duration, Instant};

use gpui::Context;
use rand::seq::IteratorRandom as _;

use super::{Model, now_ms};
use crate::backend::Request;
use crate::player::{Command, Entity, Health, Repeat};
use crate::start::Order;
use crate::web_api::library::Track;

const LIST: usize = 100;
/// Fewer songs than this are skipped one by one.
const FAR: usize = 3;
const BEFORE: usize = 20;
const STARTS_WITHIN: Duration = Duration::from_secs(5);
const LOOK_AFTER: Duration = Duration::from_millis(1500);
const SKIPS_WITHIN: Duration = Duration::from_millis(3500);
const RADIO_WITHIN: Duration = Duration::from_secs(2);

const NO_NEXT: &str = "There is no next song. Play a playlist or an album, or add songs to the queue";

/// A song that was clicked and does not play yet.
pub(super) struct Starting {
    order: Order,
    name: Option<String>,
    was: Option<String>,
    accepted: Option<Instant>,
    again: bool,
}

/// A skip that does not show yet.
pub(super) struct Skipping {
    from: Option<String>,
    asked: Instant,
    looked: bool,
}

pub(super) struct Radio {
    pub(super) track: String,
    asked: Instant,
}

/// The songs around the clicked one. With shuffle on they come from the whole list, so it is not always the same few.
fn list_around(tracks: &[Track], track: &str, shuffle: bool) -> Vec<String> {
    let uris: Vec<&String> = tracks.iter().map(|t| &t.uri).filter(|u| !u.is_empty() && !u.starts_with("spotify:local:")).collect();
    let at = uris.iter().position(|u| *u == track);
    let picked: Vec<usize> = if shuffle {
        let mut picked = (0..uris.len()).filter(|&i| Some(i) != at).choose_multiple(&mut rand::rng(), LIST - 1);
        picked.extend(at);
        picked.sort_unstable();
        picked
    } else {
        let first = at.unwrap_or(0).saturating_sub(BEFORE).min(uris.len().saturating_sub(LIST));
        (first..uris.len().min(first + LIST)).collect()
    };
    picked.into_iter().map(|i| uris[i].clone()).collect()
}

impl Model {
    /// The song to mark in a list: the clicked one right away, or the one that plays.
    pub(super) fn marked(&self) -> Option<&str> {
        self.starting.as_ref().map(|s| s.order.track.as_str()).or(self.playback.uri())
    }

    pub(super) fn player_ready(&self) -> bool {
        self.plays_elsewhere() || self.playback.health == Health::Running && self.playback.logged_in == Some(true)
    }

    pub(super) fn needs_setup(&self) -> bool {
        !self.plays_elsewhere() && matches!(self.playback.health, Health::NotInstalled | Health::Expired | Health::NoKey)
    }

    pub(super) fn order(&mut self, context: Option<String>, mut uris: Vec<String>, track: String) {
        if uris.is_empty()
            && let Some(page) = self.pages.values().find(|p| Some(&p.header.uri) == context.as_ref())
        {
            uris = list_around(&page.tracks, &track, self.playback.shuffle);
        }
        self.orders += 1;
        let order = Order { id: self.orders, context, uris, track, here: self.remote.as_ref().is_none_or(|r| crate::MOBILE && self.playback.is_this_device(&r.device)) };
        self.skipping = None;
        self.starting = (order.here && !order.track.is_empty()).then(|| Starting {
            name: self.known_track(&order.track).map(|t| t.name),
            was: self.playback.uri().map(str::to_owned),
            order: order.clone(),
            accepted: None,
            again: false,
        });
        self.list = Some(order.clone());
        self.request(Request::PlayIn(order));
    }

    /// The player on Android needs a moment for each skip. So a song further down starts like one that is tapped in its list.
    pub(super) fn starts_far(&mut self, index: usize) -> bool {
        if !crate::mobile() || index < FAR || self.plays_files() || self.jam_live() {
            return false;
        }
        let Some(song) = self.playback.upcoming.get(index).map(|q| q.item.uri.clone()) else { return false };
        let Some(list) = self.list.clone().filter(|l| l.uris.contains(&song)) else { return false };
        self.order(list.context, list.uris, song);
        true
    }

    pub(super) fn ask_radio(&mut self, track: String, sign_in: bool) {
        self.radio_for = Some(Radio { track: track.clone(), asked: Instant::now() });
        self.jam_do(crate::jam::worker::Action::Radio(track, sign_in));
    }

    /// Soloist goes on with similar songs by itself. The player on Android just stops, so the same artist goes on there.
    pub(super) fn list_ended(&mut self, song: Entity, cx: &mut Context<Self>) {
        if self.plays_files() || self.jam_live() || self.starting.is_some() {
            return;
        }
        let artist = song.decorations.creators.into_iter().find_map(|c| c.entity);
        match artist.filter(|_| !self.prefs.autoplay_off) {
            Some(artist) => {
                self.ended = Some(song.uri.clone());
                self.request(Request::MoreBy(artist, song.uri));
            }
            None => self.show_notice(NO_NEXT.into(), cx),
        }
    }

    /// The songs that go on after that one, unless the person has picked something else by now.
    pub(super) fn more_arrived(&mut self, after: String, uris: Vec<String>, cx: &mut Context<Self>) {
        if self.ended.take_if(|e| *e == after).is_none() || self.starting.is_some() {
            return;
        }
        match uris.first().cloned() {
            Some(first) => self.order(None, uris, first),
            None => self.show_notice(NO_NEXT.into(), cx),
        }
    }

    pub(super) fn started(&mut self, id: u64) {
        if let Some(s) = self.starting.as_mut().filter(|s| s.order.id == id) {
            s.accepted = Some(Instant::now());
        }
        if crate::MOBILE {
            self.request(Request::LookRemote);
        }
        self.see_start();
    }

    pub(super) fn not_started(&mut self, id: u64, text: Option<String>, cx: &mut Context<Self>) {
        if id != self.orders {
            return;
        }
        self.starting = None;
        if let Some(text) = text {
            self.show_notice(text, cx);
        }
    }

    /// Spotify may give a song another address, so its name counts too.
    pub(super) fn see_start(&mut self) {
        let Some(s) = &self.starting else { return };
        let Some(item) = &self.playback.item else { return };
        let same_name = s.name.as_deref().is_some_and(|n| !n.is_empty() && n == item.name()) && s.was.as_deref() != Some(&item.uri);
        if s.accepted.is_some() && (item.uri == s.order.track || same_name) {
            self.starting = None;
        }
    }

    pub(super) fn see_skip(&mut self) {
        if self.skipping.as_ref().is_some_and(|s| s.from.as_deref() != self.playback.uri()) {
            self.skipping = None;
        }
    }

    /// The person moved on, so nothing from before may change what plays.
    pub(super) fn forget_start(&mut self) {
        self.starting = None;
        self.radio_for = None;
        self.ended = None;
        self.waiting = None;
    }

    pub(super) fn skip(&mut self, times: usize) {
        if times == 0 || self.playback.other_account && self.remote.is_none() && !self.plays_files() {
            return;
        }
        if !self.plays_elsewhere() && !self.plays_files() {
            self.skipping = Some(Skipping { from: self.playback.uri().map(str::to_owned), asked: Instant::now(), looked: false });
        }
        self.send(std::iter::repeat_n(Command::SkipNext, times));
    }

    pub fn skip_prev(&mut self) {
        self.forget_start();
        self.skipping = None;
        self.send([Command::SkipPrev]);
    }

    pub fn watch_controls(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.radio_for.as_ref().is_some_and(|r| now.duration_since(r.asked) >= RADIO_WITHIN) {
            let track = self.radio_for.as_ref().map(|r| r.track.clone()).unwrap_or_default();
            self.radio_arrived(track, None);
        }
        self.watch_start(now, cx);
        self.watch_skip(now, cx);
    }

    fn watch_start(&mut self, now: Instant, cx: &mut Context<Self>) {
        self.see_start();
        let late = |s: &Starting| s.accepted.is_some_and(|t| now.duration_since(t) >= STARTS_WITHIN);
        let Some(mut s) = self.starting.take_if(|s| late(s)) else { return };
        if s.again || self.jam_live() || self.remote.is_some() {
            if self.playback.uri() == s.was.as_deref() && self.remote.is_none() {
                self.show_notice("Spotify did not start this song. Try again, or try another one".into(), cx);
            }
            cx.notify();
            return;
        }
        self.orders += 1;
        s.order = Order { id: self.orders, context: None, ..s.order };
        (s.accepted, s.again) = (None, true);
        self.request(Request::PlayIn(s.order.clone()));
        self.starting = Some(s);
    }

    fn watch_skip(&mut self, now: Instant, cx: &mut Context<Self>) {
        let Some(s) = &mut self.skipping else { return };
        let waited = now.duration_since(s.asked);
        if waited >= LOOK_AFTER && !s.looked {
            s.looked = true;
            self.send([Command::GetState, Command::GetQueue { limit: Some(10) }]);
        } else if waited >= SKIPS_WITHIN {
            self.skipping = None;
            if self.playback.upcoming.is_empty() {
                self.show_notice(NO_NEXT.into(), cx);
            } else if self.playback.repeat != Repeat::Track {
                self.send([Command::SkipNext]);
            }
            cx.notify();
        }
    }

    pub(super) fn player_complains(&mut self, message: &str, cx: &mut Context<Self>) {
        if self.playback.logged_in == Some(true) && (self.skipping.is_some() || self.starting.is_some()) {
            self.show_notice(format!("The player says: {message}"), cx);
        }
    }

    pub fn toggle_play(&mut self) {
        self.forget_start();
        if self.resume_file() {
            return;
        }
        let playing = !self.playback.playing();
        let active = self.playback.is_active;
        if self.plays_elsewhere() {
            self.playback.is_active = true;
        }
        let cmds = self.playback.set_playing(playing, now_ms());
        if self.plays_elsewhere() {
            self.playback.is_active = active;
        }
        self.send(cmds);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Msg;
    use crate::player::soloist::Update;
    use crate::player::{Decorations, Event, Identity, QueueEntry};
    use crate::web_api::library::PageData;
    use gpui::AppContext;

    const SOON: Duration = Duration::from_secs(30);

    fn tracks(n: usize) -> Vec<Track> {
        (0..n).map(|i| Track { uri: format!("t:{i}"), name: format!("Song {i}"), ..Default::default() }).collect()
    }

    fn song(uri: &str, name: &str) -> Entity {
        Entity { uri: uri.into(), decorations: Decorations { identity: Some(Identity { name: name.into() }), ..Default::default() }, ..Default::default() }
    }

    fn told(ev: Event) -> Msg {
        Msg::Player(Update::Event(ev))
    }

    fn model(cx: &mut gpui::TestAppContext) -> (gpui::Entity<Model>, async_channel::Receiver<Request>) {
        let (tx, rx) = async_channel::unbounded();
        let model = cx.new(|_| {
            let mut m = Model::new(tx);
            (m.playback.health, m.playback.logged_in, m.playback.is_active) = (Health::Running, Some(true), true);
            m.playback.item = Some(song("t:old", "Old"));
            let mut page = PageData { tracks: tracks(300), complete: true, ..Default::default() };
            page.header.uri = "spotify:user:me:collection".into();
            m.pages.insert(crate::nav::Route::Liked, page);
            m
        });
        (model, rx)
    }

    fn orders(rx: &async_channel::Receiver<Request>) -> Vec<Order> {
        std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|r| if let Request::PlayIn(o) = r { Some(o) } else { None }).collect()
    }

    fn commands(rx: &async_channel::Receiver<Request>) -> Vec<Command> {
        std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|r| if let Request::Player(c) = r { Some(c) } else { None }).collect()
    }

    #[test]
    fn the_list_holds_the_song_and_what_comes_after() {
        let all = tracks(300);
        let list = list_around(&all, "t:50", false);
        assert_eq!((list.len(), list[0].as_str(), list[99].as_str()), (100, "t:30", "t:129"));
        assert_eq!(list_around(&all, "t:299", false)[99], "t:299");
        assert_eq!(list_around(&all[..3], "t:1", false), ["t:0", "t:1", "t:2"]);
        let mixed = list_around(&all, "t:50", true);
        assert!(mixed.len() == 100 && mixed.contains(&"t:50".to_owned()));
        assert!(mixed.iter().any(|u| u[2..].parse::<usize>().unwrap() > 150), "shuffle reaches the whole list");
    }

    #[gpui::test]
    fn a_clicked_song_is_marked_at_once_and_followed_until_it_plays(cx: &mut gpui::TestAppContext) {
        let (model, rx) = model(cx);
        model.update(cx, |m, cx| {
            m.play_in(Some("spotify:user:me:collection".into()), Vec::new(), "t:7".into());
            assert_eq!(m.marked(), Some("t:7"));
            let sent = orders(&rx).remove(0);
            assert!(sent.uris.len() == 100 && sent.here);
            m.handle(Msg::Started(sent.id), cx);
            m.handle(told(Event::TrackChanged { item: Some(song("t:7", "Song 7")) }), cx);
            assert!(m.starting.is_none());
            m.watch_start(Instant::now() + SOON, cx);
            assert!(orders(&rx).is_empty(), "a song that plays is left alone");
        });
    }

    #[gpui::test]
    fn a_wrong_song_is_corrected_once(cx: &mut gpui::TestAppContext) {
        let (model, rx) = model(cx);
        model.update(cx, |m, cx| {
            m.play_in(Some("spotify:user:me:collection".into()), Vec::new(), "t:7".into());
            let first = orders(&rx).remove(0);
            m.handle(Msg::Started(first.id), cx);
            m.handle(told(Event::TrackChanged { item: Some(song("t:9", "Song 9")) }), cx);
            m.watch_start(Instant::now(), cx);
            assert!(orders(&rx).is_empty(), "it gets a moment");
            m.watch_start(Instant::now() + SOON, cx);
            let second = orders(&rx).remove(0);
            assert_eq!((second.context.as_deref(), second.track.as_str()), (None, "t:7"));
            m.handle(Msg::Started(second.id), cx);
            m.watch_start(Instant::now() + SOON, cx);
            assert!(orders(&rx).is_empty() && m.starting.is_none(), "no loop");
        });
    }

    #[gpui::test]
    fn the_same_song_under_another_address_counts(cx: &mut gpui::TestAppContext) {
        let (model, rx) = model(cx);
        model.update(cx, |m, cx| {
            let known = Track { uri: "spotify:track:7".into(), name: "Song 7".into(), ..Default::default() };
            m.pages.get_mut(&crate::nav::Route::Liked).unwrap().tracks.push(known);
            m.play_in(Some("spotify:user:me:collection".into()), Vec::new(), "spotify:track:7".into());
            let id = orders(&rx).remove(0).id;
            m.handle(Msg::Started(id), cx);
            m.handle(told(Event::TrackChanged { item: Some(song("t:other", "Song 7")) }), cx);
            assert!(m.starting.is_none());
        });
    }

    #[gpui::test]
    fn moving_on_stops_the_correction(cx: &mut gpui::TestAppContext) {
        let (model, rx) = model(cx);
        model.update(cx, |m, cx| {
            m.play_in(Some("spotify:user:me:collection".into()), Vec::new(), "t:7".into());
            let id = orders(&rx).remove(0).id;
            m.handle(Msg::Started(id), cx);
            m.skip_next();
            m.watch_start(Instant::now() + SOON, cx);
            assert!(orders(&rx).is_empty());
        });
    }

    #[gpui::test]
    fn a_lost_skip_is_sent_again_and_a_skip_to_nowhere_says_so(cx: &mut gpui::TestAppContext) {
        let (model, rx) = model(cx);
        model.update(cx, |m, cx| {
            m.playback.upcoming = vec![QueueEntry { uid: String::new(), source: String::new(), item: song("t:1", "Song 1") }];
            m.skip_next();
            assert_eq!(commands(&rx), [Command::SkipNext]);
            m.watch_skip(Instant::now(), cx);
            assert!(commands(&rx).is_empty());
            m.watch_skip(Instant::now() + LOOK_AFTER, cx);
            assert!(commands(&rx).contains(&Command::GetState));
            m.watch_skip(Instant::now() + SKIPS_WITHIN, cx);
            assert_eq!(commands(&rx), [Command::SkipNext]);
            m.watch_skip(Instant::now() + SOON, cx);
            assert!(commands(&rx).is_empty(), "only once");
            m.skip_next();
            m.handle(told(Event::TrackChanged { item: Some(song("t:1", "Song 1")) }), cx);
            assert!(m.skipping.is_none(), "a skip that worked is done");
            m.playback.upcoming.clear();
            m.skip_next();
            m.watch_skip(Instant::now() + SOON, cx);
            m.watch_skip(Instant::now() + SOON, cx);
            assert!(m.notice.as_ref().is_some_and(|n| n.contains("no next song")));
        });
    }

    #[gpui::test]
    fn on_a_phone_a_song_further_down_the_queue_starts_in_its_list(cx: &mut gpui::TestAppContext) {
        let (model, rx) = model(cx);
        let next = |n: usize| (1..=n).map(|i| QueueEntry { uid: String::new(), source: String::new(), item: song(&format!("t:{i}"), "") }).collect::<Vec<_>>();
        model.update(cx, |m, _| {
            m.order(None, (0..9).map(|i| format!("t:{i}")).collect(), "t:0".into());
            orders(&rx);
            m.playback.upcoming = next(8);
            m.skip_to(5);
            assert_eq!(commands(&rx), vec![Command::SkipNext; 6], "a computer skips there");
            crate::PRETEND.set(Some((411., 891.)));
            m.playback.upcoming = next(8);
            m.skip_to(1);
            assert_eq!(commands(&rx), vec![Command::SkipNext; 2]);
            m.playback.upcoming = next(8);
            m.skip_to(5);
            let sent = orders(&rx);
            assert!(sent.len() == 1 && sent[0].track == "t:6" && sent[0].uris.len() == 9);
            assert_eq!(m.playback.upcoming.len(), 2);
            crate::PRETEND.set(None);
        });
    }

    #[gpui::test]
    fn the_same_artist_goes_on_after_the_last_song(cx: &mut gpui::TestAppContext) {
        let (model, rx) = model(cx);
        let artist = Entity { uri: "a:1".into(), ..Default::default() };
        let mut song = Entity { uri: "t:old".into(), ..Default::default() };
        song.decorations.creators = vec![crate::player::Related { entity: Some(artist), ..Default::default() }];
        model.update(cx, |m, cx| {
            m.handle(Msg::ListEnded(song.clone()), cx);
            m.handle(Msg::MoreSongs("t:old".into(), vec!["t:1".into(), "t:2".into()]), cx);
            let sent = orders(&rx);
            assert!(sent.len() == 1 && sent[0].track == "t:1" && sent[0].uris == ["t:1", "t:2"]);
            m.forget_start();
            m.handle(Msg::ListEnded(song.clone()), cx);
            m.play_in(Some("spotify:album:x".into()), vec!["t:picked".into()], "t:picked".into());
            m.handle(Msg::MoreSongs("t:old".into(), vec!["t:1".into()]), cx);
            assert!(orders(&rx).iter().all(|o| o.track == "t:picked"), "the person picked another song first");
            m.forget_start();
            m.handle(Msg::ListEnded(song.clone()), cx);
            m.handle(Msg::MoreSongs("t:old".into(), Vec::new()), cx);
            assert_eq!(m.notice.take().as_deref(), Some(NO_NEXT), "the person hears why it is quiet");
            m.prefs.autoplay_off = true;
            m.handle(Msg::ListEnded(song), cx);
            assert_eq!(m.notice.take().as_deref(), Some(NO_NEXT));
        });
    }

    #[gpui::test]
    fn a_click_while_the_player_starts_waits_for_it(cx: &mut gpui::TestAppContext) {
        let (model, rx) = model(cx);
        model.update(cx, |m, cx| {
            m.handle(Msg::Player(Update::Health(Health::Starting)), cx);
            m.play_in(Some("spotify:user:me:collection".into()), Vec::new(), "t:7".into());
            assert!(orders(&rx).is_empty());
            m.handle(Msg::Player(Update::Health(Health::Running)), cx);
            m.handle(told(Event::AuthState { logged_in: true, is_active: false, device_name: String::new() }), cx);
            assert_eq!(orders(&rx).len(), 1);
        });
    }

    #[gpui::test]
    fn old_news_from_another_device_does_not_take_the_controls(cx: &mut gpui::TestAppContext) {
        let (model, rx) = model(cx);
        let phone = || crate::web_api::player::Remote {
            device: "Phone".into(),
            status: crate::player::Status::Paused,
            item: Some(song("t:phone", "Phone song")),
            position: Default::default(),
            volume: None,
            options: Default::default(),
            upcoming: Vec::new(),
        };
        model.update(cx, |m, cx| {
            m.handle(Msg::Remote(Some(phone())), cx);
            assert!(m.remote.is_none() && m.playback.uri() == Some("t:old"));
            m.handle(told(Event::DeviceChanged { is_active: false, device_name: String::new() }), cx);
            assert!(std::iter::from_fn(|| rx.try_recv().ok()).any(|r| matches!(r, Request::LookRemote)));
            m.handle(Msg::Remote(Some(phone())), cx);
            assert!(m.remote.is_some());
            m.toggle_play();
            assert!(!m.playback.is_active, "the phone plays, not this PC");
            m.handle(told(Event::DeviceChanged { is_active: true, device_name: String::new() }), cx);
            assert!(m.remote.is_none());
        });
    }
}
