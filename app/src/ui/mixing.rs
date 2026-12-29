//! Shuffle. The app keeps the order of the whole list and gives Spotify the songs as they are needed.
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui::Context;

use super::{Model, now_ms};
use engine::backend::Request;
use engine::files;
use engine::look::Shuffle;
use engine::mix::{self, Kept, Mix, Rounds, Seen};
use engine::nav::Route;
use engine::player::{Command, QueueEntry, Repeat};
use engine::queue::HANDOFF_MS;
use engine::start::Order;
use engine::web_api::library::{PageData, Track};

/// How long a list may take to load before Spotify mixes it in its own way.
const LOADS_WITHIN: Duration = Duration::from_secs(5);
/// Someone may have started another list elsewhere. One song from a queue is not that yet.
const GONE_AFTER: Duration = Duration::from_secs(8);
const SHOWN: usize = 30;
/// Fewer songs than this are skipped one by one, which is faster than a new start.
const NEAR: usize = 3;
const BACK_WITHIN_MS: f64 = 3000.;

/// A list that has to load before it can be mixed.
struct Wanted {
    list: String,
    route: Route,
    since: Instant,
    /// The song to start with. Without this the music already plays, and only the order is new.
    start: Option<String>,
}

#[derive(Default)]
pub(super) struct Mixing {
    pub(super) mix: Option<Mix>,
    rounds: Option<Rounds>,
    /// The order from before the app was closed. It counts again when its music goes on.
    pub(super) before: Option<Mix>,
    wanted: Option<Wanted>,
    /// Lists that Spotify doesn't show to other apps.
    unreadable: HashSet<String>,
    seen: Option<String>,
    gone: Option<Instant>,
    /// What Spotify would play next by itself.
    theirs: Vec<String>,
    next: Vec<QueueEntry>,
    /// Drift makes its order while it plays. It ends when the order does.
    pub(super) drift: Option<super::drifting::Drift>,
}

impl Mixing {
    pub(super) fn load() -> Self {
        Self { before: mix::load_order(), ..Default::default() }
    }

    fn rounds(&mut self) -> &mut Rounds {
        self.rounds.get_or_insert_with(Rounds::load)
    }

    fn drop_order(&mut self) {
        (self.mix, self.gone, self.seen, self.drift) = (None, None, None, None);
        self.next.clear();
    }
}

fn is_liked(list: &str) -> bool {
    list.ends_with(":collection")
}

fn loaded<'a>(pages: &'a HashMap<Route, PageData>, list: &str) -> Option<&'a PageData> {
    pages.values().find(|p| p.header.uri == list && !p.tracks.is_empty())
}

/// An artist's page only has a few of the songs, so Spotify mixes those itself.
fn readable(list: &str) -> Option<Route> {
    Route::from_uri(list).filter(|r| matches!(r, Route::Liked | Route::Playlist(_) | Route::Album(_)))
}

impl Model {
    /// What the shuffle button shows.
    pub fn shuffle(&self) -> Shuffle {
        if let Some(mix) = &self.mixing.mix {
            return mix.mode;
        }
        let theirs = if self.playback.shuffle { Shuffle::Random } else { Shuffle::Order };
        let from_elsewhere = self.list.is_none() && !self.plays_files() && self.playback.uri().is_some();
        if from_elsewhere { theirs } else { self.shuffle_wanted() }
    }

    /// The way that new lists start. Until it was picked here, Spotify's own switch says it.
    fn shuffle_wanted(&self) -> Shuffle {
        self.prefs.shuffle.unwrap_or(if self.playback.shuffle { Shuffle::Fresh } else { Shuffle::Order })
    }

    /// Spotify's own shuffle stays off, except for lists the app can't read.
    fn spotify_shuffle(&mut self, on: bool) {
        if std::mem::replace(&mut self.playback.shuffle, on) != on {
            self.send([Command::SetShuffle { enabled: on }]);
        }
    }

    pub fn toggle_shuffle(&mut self) {
        let mode = if self.shuffle().mixes() { Shuffle::Order } else { self.prefs.last_shuffle() };
        self.pick_shuffle(mode);
    }

    /// The song that plays goes on, and what comes after it gets the new order.
    pub fn pick_shuffle(&mut self, mode: Shuffle) {
        self.prefs.pick_shuffle(mode);
        // Drift has its own order. The new way counts for the next list.
        if self.mixing.drift.is_some() {
            return;
        }
        let Some(now) = self.playback.uri().map(str::to_owned) else { return };
        if self.jam_live() {
            self.spotify_shuffle(mode.mixes());
            return;
        }
        let list = self.playing_list();
        if self.plays_files() {
            self.remix_files(list, mode, &now);
            return;
        }
        if let Some(l) = list.as_deref().filter(|l| loaded(&self.pages, l).is_none() && !self.mixing.unreadable.contains(*l))
            && let Some(route) = readable(l)
        {
            self.want(l.to_owned(), route, None);
            return;
        }
        self.remix(list, mode, &now);
    }

    /// Plays a whole list mixed, like the button on its page does.
    pub fn play_shuffled(&mut self, list: String) {
        if !self.shuffle_wanted().mixes() {
            self.prefs.pick_shuffle(self.prefs.last_shuffle());
        }
        self.play_in(Some(list), Vec::new(), String::new());
    }

    /// The Play button of a list. Mixed, the order says which song is first.
    pub fn play_list(&mut self, list: String, first: String) {
        let first = if self.shuffle_wanted().mixes() { String::new() } else { first };
        self.play_in(Some(list), Vec::new(), first);
    }

    fn want(&mut self, list: String, route: Route, start: Option<String>) {
        self.mixing.wanted = Some(Wanted { list, route: route.clone(), since: Instant::now(), start });
        self.request(Request::LoadPage(route));
    }

    pub(super) fn plays_list(&self, list: &str) -> bool {
        self.front().is_some() && self.playing_list().as_deref() == Some(list)
    }

    fn playing_list(&self) -> Option<String> {
        let mixed = self.mixing.mix.as_ref().and_then(|m| m.list.clone());
        let started = || self.list.as_ref().and_then(|o| o.context.clone());
        let heard = || self.playback.context.as_ref().map(|c| c.uri.clone()).filter(|c| !c.is_empty());
        mixed.or_else(started).or_else(heard)
    }

    /// An order that grows while it plays starts with these songs.
    pub(super) fn begin_growing(&mut self, drift: super::drifting::Drift, songs: &[Track]) {
        self.mixing.wanted = None;
        self.mixing.drop_order();
        self.mixing.mix = Mix::new(None, songs, true, Shuffle::Order, None, &HashSet::new());
        self.mixing.drift = Some(drift);
        self.spotify_shuffle(false);
        self.play_mix(0);
    }

    /// Changes the order while it plays.
    fn remix(&mut self, list: Option<String>, mode: Shuffle, now: &str) {
        // Spotify already plays it in order.
        if self.mixing.mix.is_none() && !mode.mixes() {
            self.spotify_shuffle(false);
            return;
        }
        self.make_mix(list, mode, Some(now));
        let mixed = self.mixing.mix.as_ref().is_some_and(|m| m.len() > 1);
        if !mixed {
            self.mixing.drop_order();
            self.spotify_shuffle(mode.mixes());
            return;
        }
        if let Some(mix) = &mut self.mixing.mix {
            if let Some(handed) = self.held.handed() {
                mix.then(handed);
            }
            mix.take_over();
        }
        self.spotify_shuffle(false);
        self.show_next();
    }

    /// Makes the order from the songs of the list, or from the ones that were shown together.
    fn make_mix(&mut self, list: Option<String>, mode: Shuffle, first: Option<&str>) {
        let shown: Vec<Track> = match list.as_deref().and_then(|l| loaded(&self.pages, l)) {
            Some(_) => Vec::new(),
            None => {
                let uris = self.list.iter().flat_map(|o| &o.uris);
                uris.map(|u| self.known_track(u).unwrap_or_else(|| Track { uri: u.clone(), ..Default::default() })).collect()
            }
        };
        let page = list.as_deref().and_then(|l| loaded(&self.pages, l));
        let (tracks, complete) = page.map_or((&shown, true), |p| (&p.tracks, p.complete));
        let heard = list.as_deref().filter(|_| mode == Shuffle::Fresh).map(|l| self.mixing.rounds().heard(l)).unwrap_or_default();
        let mix = Mix::new(list, tracks, complete, mode, first, &heard);
        self.mixing.drop_order();
        self.mixing.before = None;
        self.mixing.mix = mix;
        self.keep_order();
    }

    /// Plays on where the app was closed.
    pub(super) fn go_on_with_order(&mut self) {
        let Some(mix) = self.mixing.before.take() else { return };
        if self.needs_setup() {
            self.mixing.before = Some(mix);
            return;
        }
        self.forget_start();
        let (list, now, place) = (mix.list.clone(), mix.now().to_owned(), mix.place());
        self.mixing.drop_order();
        self.list = Some(Order { context: list, track: now, ..Default::default() });
        self.mixing.mix = Some(mix);
        self.spotify_shuffle(false);
        self.play_mix(place);
    }

    pub(super) fn keep_order(&self) {
        if let Some(mix) = &self.mixing.mix {
            mix::keep(Kept::Order(mix.clone()));
        }
    }

    /// Starts a list or a song. Who decides about the order depends on the list.
    pub(super) fn order(&mut self, context: Option<String>, uris: Vec<String>, track: String) {
        self.mixing.wanted = None;
        self.mixing.drop_order();
        if self.jam_live() {
            return self.send_order(Order { context, uris, track, ..Default::default() });
        }
        if context.as_deref() == Some(super::dj::DJ) {
            self.spotify_shuffle(false);
            return self.send_order(Order { context, ..Default::default() });
        }
        let mode = self.shuffle_wanted();
        let list = context.clone().filter(|_| uris.is_empty());
        let few = uris.len() < 2;
        match &list {
            Some(l) if mode.mixes() || is_liked(l) => match readable(l) {
                Some(route) if loaded(&self.pages, l).is_none() && !self.mixing.unreadable.contains(l) => return self.want(l.clone(), route, Some(track)),
                Some(_) if loaded(&self.pages, l).is_some() => {}
                _ => {
                    self.spotify_shuffle(mode.mixes());
                    return self.send_order(Order { context, uris, track, ..Default::default() });
                }
            },
            None if mode.mixes() && !few => {}
            _ => {
                self.spotify_shuffle(false);
                return self.send_order(Order { context, uris, track, ..Default::default() });
            }
        }
        self.list = Some(Order { context: context.clone(), uris, track: track.clone(), ..Default::default() });
        self.make_mix(list, mode, Some(&track));
        self.spotify_shuffle(false);
        match &self.mixing.mix {
            Some(mix) => self.play_mix(mix.place()),
            None => self.send_order(Order { context, track, ..Default::default() }),
        }
    }

    /// Starts the order at that place. Spotify gets the next hundred songs from there.
    pub(super) fn play_mix(&mut self, from: usize) {
        let Some(mix) = &mut self.mixing.mix else { return };
        let (uris, track, context) = (mix.batch(from), mix.now().to_owned(), mix.list.clone());
        (self.mixing.seen, self.mixing.gone) = (None, None);
        self.show_next();
        self.send_order(Order { context, uris, track, mixed: true, ..Default::default() });
    }

    /// The list is over and goes on from the start. Mixed lists get a new order.
    fn next_round(&mut self) {
        let Some((list, mode, now)) = self.mixing.mix.as_ref().map(|m| (m.list.clone(), m.mode, m.now().to_owned())) else { return };
        if mode.mixes() {
            self.make_mix(list, mode, Some(&now));
            self.mixing.seen = Some(now);
        }
        if let Some(mix) = &mut self.mixing.mix {
            mix.wrap();
        }
        self.show_next();
    }

    /// Hands Spotify the next song shortly before this one ends.
    pub(super) fn feed_mix(&mut self, remaining: f64, now: f64) {
        if self.playback.repeat == Repeat::Track || remaining > HANDOFF_MS || !self.held.items().is_empty() || self.mixing.gone.is_some() || self.jam_live() {
            return;
        }
        let around = self.playback.repeat == Repeat::Context && self.mixing.drift.is_none();
        if around && self.mixing.mix.as_ref().is_some_and(|m| m.is_last() && m.len() > 1) {
            self.next_round();
        }
        self.check_batch();
        let Some(next) = self.mixing.mix.as_ref().and_then(Mix::due).map(str::to_owned) else { return };
        let current = self.playback.uri().map(str::to_owned);
        if self.held.lend(&next, current.as_deref(), now) {
            self.send([Command::AddToQueue { uri: next }]);
        }
    }

    /// Spotify may not have the songs it was given, for example when it refused the list. Then each one is handed over.
    fn check_batch(&mut self) {
        let Some(mix) = self.mixing.mix.as_ref().filter(|m| m.sent(m.place() + 1)) else { return };
        let upcoming = &self.playback.upcoming;
        let known = |uri: &String| {
            let name = self.mixing.next.iter().find(|q| q.item.uri == *uri).map(|q| q.item.name()).filter(|n| !n.is_empty());
            upcoming.iter().any(|q| q.item.uri == *uri || name == Some(q.item.name()))
        };
        if !upcoming.is_empty() && !mix.next(NEAR).iter().any(known)
            && let Some(mix) = &mut self.mixing.mix
        {
            mix.take_over();
        }
    }

    /// True when the order took care of the skip.
    pub(super) fn skip_in_mix(&mut self) -> bool {
        if !self.held.items().is_empty() || self.held.handed().is_some() || self.jam_live() || self.plays_files() || self.mixing.gone.is_some() {
            return false;
        }
        let Some(mix) = &self.mixing.mix else { return false };
        let next = mix.place() + 1;
        if mix.sent(next) {
            return false;
        }
        if next < mix.len() {
            self.play_mix(next);
            return true;
        }
        if self.mixing.drift.is_some() {
            self.switch_it_up();
            return true;
        }
        if self.playback.repeat == Repeat::Context && mix.len() > 1 {
            self.next_round();
            self.play_mix(1);
            return true;
        }
        false
    }

    pub(super) fn back_in_mix(&mut self) -> bool {
        if self.plays_files() || self.jam_live() || self.mixing.gone.is_some() {
            return false;
        }
        let Some(mix) = self.mixing.mix.as_ref().filter(|m| self.playback.uri() == Some(m.now())) else { return false };
        let at = mix.place();
        if at == 0 || mix.sent(at - 1) {
            return false;
        }
        if self.playback.position_at(now_ms()) > BACK_WITHIN_MS {
            self.seek_start(0.);
        } else {
            self.play_mix(at - 1);
        }
        true
    }

    /// Goes to a song from the list of what comes next. True when the order took care of it.
    pub(super) fn jump_in_mix(&mut self, index: usize) -> bool {
        let queued = self.queued_elsewhere().count();
        if index < queued || self.plays_files() || self.jam_live() {
            return false;
        }
        let Some(mix) = &self.mixing.mix else { return false };
        let to = mix.place() + 1 + index - queued;
        if to >= mix.len() {
            return false;
        }
        if mix.sent(to) && index < NEAR && !engine::mobile() && self.held.handed().is_none() {
            self.skip(index + 1);
        } else {
            self.play_mix(to);
        }
        true
    }

    fn queued_elsewhere(&self) -> impl Iterator<Item = &QueueEntry> {
        let handed = self.held.handed();
        self.playback.upcoming.iter().take_while(|q| q.source == "queue").filter(move |q| Some(q.item.uri.as_str()) != handed)
    }

    /// What plays after this song, as every screen shows it.
    pub fn next_up(&self) -> Vec<QueueEntry> {
        if self.mixing.mix.is_none() || self.plays_files() || self.jam_live() {
            return self.playback.upcoming.clone();
        }
        self.queued_elsewhere().chain(&self.mixing.next).cloned().collect()
    }

    pub(super) fn show_next(&mut self) {
        let Some(mix) = &self.mixing.mix else { return self.mixing.next.clear() };
        let wanted = mix.next(SHOWN);
        let ours: HashSet<&str> = wanted.iter().map(String::as_str).collect();
        let page = mix.list.as_deref().and_then(|l| loaded(&self.pages, l));
        let known: HashMap<&str, &Track> = page.iter().flat_map(|p| &p.tracks).filter(|t| ours.contains(t.uri.as_str())).map(|t| (t.uri.as_str(), t)).collect();
        let entry = |uri: &String| {
            let track = known.get(uri.as_str()).map(|t| (*t).clone()).or_else(|| self.known_track(uri));
            QueueEntry { uid: String::new(), source: "context".into(), item: track.unwrap_or_else(|| Track { uri: uri.clone(), ..Default::default() }).entity() }
        };
        self.mixing.next = wanted.iter().map(entry).collect();
    }

    /// Another song is on, so the order moves along.
    pub(super) fn mix_moved(&mut self) {
        let Some(item) = &self.playback.item else { return };
        if self.mixing.seen.as_deref() == Some(&item.uri) {
            self.note_theirs();
            return;
        }
        let (uri, name) = (item.uri.clone(), item.name().to_owned());
        if self.mixing.mix.is_none()
            && let Some(mut before) = self.mixing.before.take()
            && self.list.is_none()
            && !self.plays_files()
            && before.pick_up(&uri)
        {
            self.mixing.mix = Some(before);
        }
        let Some(mix) = &self.mixing.mix else { return };
        // Spotify may give a song another address, so its name counts too.
        let near = [mix.now().to_owned()].into_iter().chain(mix.next(1).iter().cloned());
        let twin = near.into_iter().find(|u| *u != uri && !name.is_empty() && self.known_track(u).is_some_and(|t| t.name == name));
        if self.starting.is_some() && mix.now() != uri && twin.as_deref() != Some(mix.now()) {
            return;
        }
        self.mixing.seen = Some(uri.clone());
        let files = self.plays_files();
        let Some(mix) = &mut self.mixing.mix else { return };
        if mix.see(&uri, |u| twin.as_deref() == Some(u)) == Seen::Elsewhere {
            let went_on = self.mixing.theirs.contains(&uri) && !self.held.was_handed(&uri);
            // Spotify moved on to its own next song before it got the right one.
            if went_on && mix.due().is_some() && !files {
                let next = mix.place() + 1;
                self.play_mix(next);
            } else if !self.held.was_handed(&uri) {
                self.mixing.gone.get_or_insert_with(Instant::now);
            }
            self.note_theirs();
            return;
        }
        self.mixing.gone = None;
        self.note_heard();
        self.note_theirs();
        self.drift_moved();
        self.show_next();
    }

    fn note_theirs(&mut self) {
        let theirs = self.playback.upcoming.iter().filter(|q| q.source != "queue").take(NEAR);
        self.mixing.theirs = theirs.map(|q| q.item.uri.clone()).collect();
    }

    /// Fresh remembers which songs of the list were already on.
    fn note_heard(&mut self) {
        let Some(mix) = self.mixing.mix.as_ref().filter(|m| m.mode == Shuffle::Fresh) else { return };
        let (Some(list), now) = (mix.list.clone(), mix.now().to_owned()) else { return };
        let rounds = self.mixing.rounds.get_or_insert_with(Rounds::load);
        let Some(page) = loaded(&self.pages, &list).filter(|p| p.complete) else { return };
        rounds.note(&list, &now, &page.tracks);
        mix::keep(Kept::Rounds(rounds.clone()));
    }

    /// Once a second: gives up on lists that don't load, and on an order nobody plays from any more.
    pub(super) fn watch_mix(&mut self, cx: &mut Context<Self>) {
        if self.mixing.wanted.as_ref().is_some_and(|w| w.since.elapsed() > LOADS_WITHIN) {
            self.mix_without_list();
            cx.notify();
        }
        let Some(mix) = self.mixing.mix.as_ref().filter(|_| self.mixing.gone.is_some_and(|t| t.elapsed() > GONE_AFTER)) else { return };
        let comes = mix.next(NEAR).iter().any(|u| self.playback.upcoming.iter().any(|q| q.item.uri == *u));
        if !comes && self.starting.is_none() {
            self.mixing.drop_order();
            self.list = None;
            cx.notify();
        }
    }

    /// The list can't be read, so Spotify mixes it.
    fn mix_without_list(&mut self) {
        let Some(wanted) = self.mixing.wanted.take() else { return };
        self.mixing.unreadable.insert(wanted.list.clone());
        self.mixing.drop_order();
        let mixes = self.shuffle_wanted().mixes();
        self.spotify_shuffle(mixes);
        if let Some(track) = wanted.start {
            self.send_order(Order { context: Some(wanted.list), track, ..Default::default() });
        }
    }

    pub(super) fn mix_page_failed(&mut self, route: &Route) {
        if self.mixing.wanted.as_ref().is_some_and(|w| w.route == *route) {
            self.mix_without_list();
        }
    }

    pub(super) fn mix_page_arrived(&mut self, route: &Route) {
        let Some(page) = self.pages.get(route) else { return };
        // Liked Songs has the person's own address, which only the page knows.
        let list = page.header.uri.clone();
        if self.mixing.wanted.as_ref().is_some_and(|w| w.route == *route) {
            if page.tracks.is_empty() {
                if page.complete {
                    self.mix_without_list();
                }
                return;
            }
            match self.mixing.wanted.take().and_then(|w| w.start) {
                Some(track) => self.order(Some(list), Vec::new(), track),
                None => {
                    if let Some(now) = self.playback.uri().map(str::to_owned) {
                        self.remix(Some(list), self.shuffle_wanted(), &now);
                    }
                }
            }
            return;
        }
        let Some(mix) = self.mixing.mix.as_mut().filter(|m| m.list.as_ref() == Some(&list)) else { return };
        // A long list arrives in many parts. A new order for each of them would only cost time.
        if !page.complete && page.tracks.len() < 2 * mix.len() {
            return;
        }
        let heard = if mix.mode == Shuffle::Fresh { self.mixing.rounds.get_or_insert_with(Rounds::load).heard(&list) } else { HashSet::new() };
        if mix.update(&page.tracks, page.complete, &heard) {
            self.keep_order();
        }
        self.show_next();
    }

    /// The person's own songs in the order they play in, and the one that is first.
    pub(super) fn mix_files(&mut self, list: Option<String>, tracks: &[Track], track: &str) -> (Vec<String>, String) {
        self.mixing.wanted = None;
        let mode = self.shuffle_wanted();
        let heard = list.as_deref().filter(|_| mode == Shuffle::Fresh).map(|l| self.mixing.rounds().heard(l)).unwrap_or_default();
        self.mixing.drop_order();
        self.mixing.mix = Mix::new(list, tracks, true, mode, Some(track), &heard);
        self.mixing.mix.as_ref().map(|m| (m.all().to_vec(), m.now().to_owned())).unwrap_or_default()
    }

    fn remix_files(&mut self, list: Option<String>, mode: Shuffle, now: &str) {
        let had: HashSet<String> = self.mixing.mix.iter().flat_map(|m| m.all().iter().cloned()).collect();
        let mut page = files::page(&self.files.list, list.as_deref().unwrap_or(files::ALL));
        // A search or a few picked songs are not a whole list.
        if list.is_none() {
            page.tracks.retain(|t| had.contains(&t.uri));
        }
        let (order, _) = self.mix_files(list, &page.tracks, now);
        debug_assert_eq!(self.shuffle(), mode);
        self.request(Request::OrderFiles(files::pick(&self.files.list, &order)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::backend::Msg;
    use engine::player::soloist::Update;
    use engine::player::{Decorations, Entity, Event, Health, Identity, Position, Status};
    use gpui::AppContext;

    const LIKED: &str = "spotify:user:me:collection";
    const MIXES: [Shuffle; 3] = [Shuffle::Fresh, Shuffle::Random, Shuffle::Rediscover];

    fn track(i: usize) -> Track {
        Track { uri: format!("t:{i}"), name: format!("Song {i}"), duration_ms: 200_000, added: format!("2{i:03}-01-01"), ..Default::default() }
    }

    fn song(uri: &str) -> Entity {
        let name = uri.replace("t:", "Song ");
        let playback = Some(engine::player::EntityPlayback { duration_ms: 200_000. });
        Entity { uri: uri.into(), decorations: Decorations { identity: Some(Identity { name }), playback, ..Default::default() }, ..Default::default() }
    }

    fn page(uri: &str, n: usize, complete: bool) -> PageData {
        let mut page = PageData { tracks: (0..n).map(track).collect(), complete, ..Default::default() };
        page.header.uri = uri.into();
        page
    }

    struct Player {
        rx: async_channel::Receiver<Request>,
        list: Vec<String>,
        queue: Vec<String>,
        at: usize,
        now: String,
    }

    /// Plays like Spotify does: its queue first, then the rest of the list it was given.
    impl Player {
        fn obey(&mut self) -> Vec<Request> {
            let mut other = Vec::new();
            while let Ok(r) = self.rx.try_recv() {
                match r {
                    Request::PlayIn(o) => {
                        (self.list, self.queue) = (if o.uris.is_empty() { vec![o.track.clone()] } else { o.uris.clone() }, Vec::new());
                        self.at = self.list.iter().position(|u| *u == o.track).unwrap_or(0);
                        self.now = self.list[self.at].clone();
                        other.push(Request::PlayIn(o));
                    }
                    Request::Player(Command::AddToQueue { uri }) => self.queue.push(uri),
                    Request::Player(Command::SkipNext) => self.go_on(),
                    Request::Player(Command::SkipPrev) => {
                        self.at = self.at.saturating_sub(1);
                        self.now = self.list[self.at].clone();
                    }
                    r => other.push(r),
                }
            }
            other
        }

        fn go_on(&mut self) {
            if self.queue.is_empty() {
                self.at += 1;
                self.now = self.list.get(self.at).cloned().unwrap_or_else(|| "t:similar".into());
            } else {
                self.now = self.queue.remove(0);
            }
        }

        fn tell(&self, m: &mut Model, position_ms: f64, cx: &mut Context<Model>) {
            let entry = |source: &str, u: &String| QueueEntry { uid: String::new(), source: source.into(), item: song(u) };
            let rest = self.list.iter().skip(self.at + 1).map(|u| entry("context", u));
            let upcoming = self.queue.iter().map(|u| entry("queue", u)).chain(rest).take(10).collect();
            for event in [
                Event::TrackChanged { item: Some(song(&self.now)) },
                Event::PlaybackChanged { status: Status::Playing },
                Event::PositionSync { position: Position { position_ms, timestamp_ms: now_ms(), speed: 1., ..Default::default() } },
                Event::QueueChanged { upcoming },
            ] {
                m.handle(Msg::Player(Update::Event(event)), cx);
            }
        }

        /// One song from its start to its end.
        fn whole_song(&mut self, m: &mut Model, cx: &mut Context<Model>) -> String {
            self.obey();
            m.starting = None;
            self.tell(m, 0., cx);
            m.feed_queue();
            let was = self.now.clone();
            self.tell(m, 195_000., cx);
            m.feed_queue();
            self.obey();
            self.go_on();
            was
        }
    }

    fn model(cx: &mut gpui::TestAppContext, songs: usize) -> (gpui::Entity<Model>, Player) {
        let (tx, rx) = async_channel::unbounded();
        let model = cx.new(|_| {
            let mut m = Model::new(tx);
            (m.playback.health, m.playback.logged_in, m.playback.is_active) = (Health::Running, Some(true), true);
            m.pages.insert(Route::Liked, page(LIKED, songs, true));
            m
        });
        (model, Player { rx, list: Vec::new(), queue: Vec::new(), at: 0, now: String::new() })
    }

    fn sorted(mut all: Vec<String>) -> Vec<String> {
        all.sort();
        all
    }

    #[gpui::test]
    fn every_way_plays_the_whole_list_once(cx: &mut gpui::TestAppContext) {
        for &mode in Shuffle::ALL {
            let (model, mut player) = model(cx, 250);
            model.update(cx, |m, cx| {
                m.pick_shuffle(mode);
                m.play_list(LIKED.into(), "t:0".into());
                let heard: Vec<String> = (0..250).map(|_| player.whole_song(m, cx)).collect();
                if mode == Shuffle::Order {
                    assert_eq!(heard[..3], ["t:0", "t:1", "t:2"]);
                }
                assert_eq!(sorted(heard), sorted((0..250).map(|i| track(i).uri).collect()), "{mode:?}");
            });
        }
    }

    #[gpui::test]
    fn the_same_six_songs_are_a_thing_of_the_past(cx: &mut gpui::TestAppContext) {
        let (model, mut player) = model(cx, 1000);
        model.update(cx, |m, cx| {
            let mut first: Vec<String> = Vec::new();
            for _ in 0..20 {
                m.play_shuffled(LIKED.into());
                first.extend((0..6).map(|_| player.whole_song(m, cx)));
            }
            let different = first.iter().collect::<HashSet<_>>().len();
            assert_eq!(different, 120, "twenty starts, and no song twice");
        });
    }

    #[gpui::test]
    fn changing_it_keeps_the_song_and_only_changes_what_comes_next(cx: &mut gpui::TestAppContext) {
        let (model, mut player) = model(cx, 200);
        model.update(cx, |m, cx| {
            m.play_in(Some(LIKED.into()), Vec::new(), "t:10".into());
            player.obey();
            m.starting = None;
            player.tell(m, 1000., cx);
            for mode in MIXES {
                m.pick_shuffle(mode);
                assert_eq!(m.shuffle(), mode);
                assert!(!player.obey().iter().any(|r| matches!(r, Request::PlayIn(_))), "the song goes on");
                let shown: Vec<String> = m.next_up().iter().map(|q| q.item.uri.clone()).collect();
                assert_ne!(shown[..3], ["t:11", "t:12", "t:13"]);
                assert_eq!(player.whole_song(m, cx), "t:10");
                assert_eq!(player.now, shown[0], "what was shown is what plays");
                player.tell(m, 1000., cx);
                player.now = "t:10".into();
                player.tell(m, 1000., cx);
            }
            m.toggle_shuffle();
            assert_eq!(m.shuffle(), Shuffle::Order);
            player.whole_song(m, cx);
            assert_eq!(player.now, "t:11", "in order again from the song that plays");
            m.toggle_shuffle();
            assert_eq!(m.shuffle(), Shuffle::Rediscover, "the button brings back the last way");
        });
    }

    #[gpui::test]
    fn a_change_in_the_last_seconds_still_shows_what_plays(cx: &mut gpui::TestAppContext) {
        let (model, mut player) = model(cx, 200);
        model.update(cx, |m, cx| {
            m.play_in(Some(LIKED.into()), Vec::new(), "t:10".into());
            player.obey();
            m.starting = None;
            player.tell(m, 1000., cx);
            m.pick_shuffle(Shuffle::Random);
            player.tell(m, 195_000., cx);
            m.feed_queue();
            player.obey();
            let handed = player.queue[0].clone();
            for mode in [Shuffle::Fresh, Shuffle::Order] {
                m.pick_shuffle(mode);
                assert_eq!(m.next_up()[0].item.uri, handed, "Spotify already has it");
            }
            player.go_on();
            player.whole_song(m, cx);
            assert_eq!(player.now, "t:11", "in order again after it");
        });
    }

    #[gpui::test]
    fn skipping_back_and_forth_follows_the_order_everywhere(cx: &mut gpui::TestAppContext) {
        let (model, mut player) = model(cx, 300);
        model.update(cx, |m, cx| {
            m.pick_shuffle(Shuffle::Fresh);
            m.play_list(LIKED.into(), String::new());
            let mut order = Vec::new();
            for _ in 0..150 {
                player.obey();
                m.starting = None;
                player.tell(m, 1000., cx);
                order.push(player.now.clone());
                m.skip_next();
            }
            player.obey();
            assert_eq!(order.iter().collect::<HashSet<_>>().len(), 150);
            m.starting = None;
            player.tell(m, 1000., cx);
            m.skip_prev();
            player.obey();
            assert_eq!(player.now, order[149]);
            m.starting = None;
            player.tell(m, 1000., cx);
            let far = m.next_up()[20].item.uri.clone();
            m.skip_to(20);
            player.obey();
            assert_eq!(player.now, far, "a tap in the list goes to that song");
        });
    }

    #[gpui::test]
    fn the_queue_goes_first_and_the_order_goes_on_after_it(cx: &mut gpui::TestAppContext) {
        let (model, mut player) = model(cx, 30);
        model.update(cx, |m, cx| {
            m.pick_shuffle(Shuffle::Random);
            m.play_list(LIKED.into(), String::new());
            player.whole_song(m, cx);
            player.obey();
            m.starting = None;
            player.tell(m, 1000., cx);
            m.pick_shuffle(Shuffle::Fresh);
            let next = m.next_up()[0].item.uri.clone();
            m.held.push(engine::queue::Held { uri: "t:mine".into(), name: "Mine".into(), artists: String::new(), cover: None });
            player.whole_song(m, cx);
            assert_eq!(player.whole_song(m, cx), "t:mine");
            assert_eq!(player.now, next);
        });
    }

    #[gpui::test]
    fn a_list_that_is_not_loaded_is_loaded_first(cx: &mut gpui::TestAppContext) {
        let (model, mut player) = model(cx, 10);
        let route = Route::Playlist("big".into());
        let list = "spotify:playlist:big";
        model.update(cx, |m, cx| {
            m.pick_shuffle(Shuffle::Fresh);
            m.play_list(list.into(), String::new());
            let asked = player.obey();
            assert!(asked.iter().any(|r| matches!(r, Request::LoadPage(r) if *r == route)) && player.now.is_empty());
            m.handle(Msg::Page(route.clone(), page(list, 50, false)), cx);
            player.obey();
            assert!(!player.now.is_empty(), "it starts with the first part");
            m.handle(Msg::Page(route.clone(), page(list, 400, true)), cx);
            let heard: Vec<String> = (0..400).map(|_| player.whole_song(m, cx)).collect();
            assert_eq!(heard.iter().collect::<HashSet<_>>().len(), 400, "and the rest joins in");
        });
    }

    #[gpui::test]
    fn a_list_nobody_can_read_is_mixed_by_spotify(cx: &mut gpui::TestAppContext) {
        let (model, mut player) = model(cx, 10);
        let (route, list) = (Route::Playlist("theirs".into()), "spotify:playlist:theirs");
        model.update(cx, |m, cx| {
            m.pick_shuffle(Shuffle::Fresh);
            m.play_list(list.into(), String::new());
            player.obey();
            m.handle(Msg::PageFailed(route, "Not found".into()), cx);
            let sent = player.obey();
            assert!(sent.iter().any(|r| matches!(r, Request::PlayIn(o) if o.context.as_deref() == Some(list) && !o.mixed)));
            assert!(sent.iter().any(|r| matches!(r, Request::Player(Command::SetShuffle { enabled: true }))));
            m.play_list(list.into(), String::new());
            assert!(!player.obey().iter().any(|r| matches!(r, Request::LoadPage(_))), "it does not ask twice");
        });
    }

    #[gpui::test]
    fn a_skip_from_elsewhere_still_gets_the_right_song(cx: &mut gpui::TestAppContext) {
        let (model, mut player) = model(cx, 100);
        model.update(cx, |m, cx| {
            m.play_in(Some(LIKED.into()), Vec::new(), "t:10".into());
            player.obey();
            m.starting = None;
            player.tell(m, 1000., cx);
            m.pick_shuffle(Shuffle::Fresh);
            let next = m.next_up()[0].item.uri.clone();
            player.tell(m, 2000., cx);
            player.go_on();
            player.tell(m, 0., cx);
            player.obey();
            assert_eq!(player.now, next);
        });
    }

    #[gpui::test]
    fn another_list_from_another_device_ends_the_order(cx: &mut gpui::TestAppContext) {
        let (model, mut player) = model(cx, 100);
        model.update(cx, |m, cx| {
            m.pick_shuffle(Shuffle::Fresh);
            m.play_list(LIKED.into(), String::new());
            player.whole_song(m, cx);
            player.obey();
            (player.list, player.at, player.now) = (vec!["x:1".into(), "x:2".into()], 0, "x:1".into());
            player.tell(m, 1000., cx);
            m.mixing.gone = Some(Instant::now() - 2 * GONE_AFTER);
            m.watch_mix(cx);
            assert!(m.mixing.mix.is_none() && m.shuffle() == Shuffle::Order);
            player.tell(m, 195_000., cx);
            m.feed_queue();
            player.obey();
            assert!(player.queue.is_empty(), "the app keeps out of it");
        });
    }

    #[gpui::test]
    fn repeating_a_list_begins_a_new_round(cx: &mut gpui::TestAppContext) {
        let (model, mut player) = model(cx, 12);
        model.update(cx, |m, cx| {
            m.playback.repeat = Repeat::Context;
            m.pick_shuffle(Shuffle::Fresh);
            m.play_list(LIKED.into(), String::new());
            let heard: Vec<String> = (0..36).map(|_| player.whole_song(m, cx)).collect();
            for round in heard.chunks(12) {
                assert!(round.iter().collect::<HashSet<_>>().len() >= 11, "{round:?}");
            }
            m.playback.repeat = Repeat::Off;
        });
    }
}
