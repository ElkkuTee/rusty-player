//! Drift in the player: which songs come next, and what its buttons do.
use std::collections::{HashMap, HashSet};

use gpui::Context;

use super::Model;
use engine::backend::Request;
use engine::drift::{self, A_SET, Known, Trip, genres};
use engine::nav::Route;
use engine::web_api::library::Track;

/// Where the slider starts: a little more new than known.
const USUAL_NEW: u8 = 60;
/// Genres that are tried when one has no songs, before Drift gives up.
const TRIES: usize = 4;
/// Two quick changes in a row mean that this corner of the dial is not it.
const RESTLESS: usize = 2;

pub(super) const NO_ANSWER: &str = "Spotify did not answer, so Drift has no songs. Try again in a moment";

#[derive(Default)]
pub struct Drift {
    pub trip: Trip,
    songs: HashMap<usize, Vec<Track>>,
    by_uri: HashMap<String, Track>,
    asked: HashSet<usize>,
    asked_artists: HashMap<usize, Vec<String>>,
    played: HashSet<String>,
    /// The genre that is looked up for the next stop.
    looking: Option<usize>,
    empty: usize,
    switches: usize,
    /// Someone pressed the button before the next songs were there.
    hurry: bool,
}

impl Drift {
    pub(super) fn song(&self, uri: &str) -> Option<&Track> {
        self.by_uri.get(uri)
    }
}

/// What the Drift page shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Dial {
    pub genre: usize,
    pub next: Option<usize>,
    pub stay: bool,
    /// Still looking for the first songs.
    pub tuning: bool,
}

impl Model {
    pub fn drift_new(&self) -> u8 {
        self.prefs.drift_new.unwrap_or(USUAL_NEW).min(100)
    }

    fn known(&self) -> Known {
        let liked = self.pages.get(&Route::Liked).into_iter().flat_map(|p| &p.tracks);
        let followed = self.library.iter().flat_map(|l| &l.artists).map(|c| c.name.as_str());
        Known::of(liked, followed)
    }

    /// Where Drift would start now.
    pub fn drift_start(&self) -> usize {
        self.known().first_stop(&mut rand::rng())
    }

    /// Where Drift is now, if it is on.
    pub fn dial(&self) -> Option<Dial> {
        if let Some(d) = &self.tuning {
            return Some(Dial { genre: d.looking?, next: None, stay: d.trip.stay, tuning: true });
        }
        let (d, place) = (self.mixing.drift.as_ref()?, self.mixing.mix.as_ref()?.place());
        let next = d.trip.next(place).map(|(_, genre)| genre).or(d.looking);
        Some(Dial { genre: d.trip.genre(place)?, next, stay: d.trip.stay, tuning: false })
    }

    /// Turns Drift on, at a genre from the library or at the one that was picked.
    pub fn drift(&mut self, genre: Option<usize>) {
        if self.needs_setup() {
            return;
        }
        if !self.pages.contains_key(&Route::Liked) {
            self.request(Request::LoadPage(Route::Liked));
        }
        self.forget_start();
        let genre = genre.unwrap_or_else(|| self.drift_start());
        self.tuning = Some(Drift::default());
        self.look_up(genre);
    }

    fn drift_now(&mut self) -> Option<&mut Drift> {
        self.tuning.as_mut().or(self.mixing.drift.as_mut())
    }

    fn look_up(&mut self, genre: usize) {
        let (known, new) = (self.known(), f32::from(self.drift_new()) / 100.);
        let Some(d) = self.drift_now() else { return };
        d.looking = Some(genre);
        let had = d.asked_artists.entry(genre).or_default();
        let artists = drift::artists_for(genre, &known, new, had, &mut rand::rng());
        had.extend(artists.iter().cloned());
        d.asked.insert(genre);
        self.request(Request::DriftSongs { genre, artists });
    }

    pub(super) fn drift_songs(&mut self, genre: usize, songs: Vec<Track>, last: bool, cx: &mut Context<Self>) {
        let (known, new) = (self.known(), f32::from(self.drift_new()) / 100.);
        let Some(d) = self.drift_now() else { return };
        let have = d.songs.entry(genre).or_default();
        for song in songs {
            if !have.iter().any(|t| t.uri == song.uri) {
                have.push(song);
            }
        }
        if d.looking != Some(genre) {
            return;
        }
        // The first song should not wait for the last answer.
        let artists = have.iter().filter_map(|t| t.artists.first()).map(|a| &a.name).collect::<HashSet<_>>().len();
        if !last && artists < A_SET {
            return;
        }
        let set = drift::a_set(have, &known, new, &d.played, &mut rand::rng());
        if set.is_empty() {
            if last {
                self.nothing_there(genre, cx);
            }
            return;
        }
        d.looking = None;
        d.empty = 0;
        d.played.extend(set.iter().map(|t| t.uri.clone()));
        d.by_uri.extend(set.iter().map(|t| (t.uri.clone(), t.clone())));
        let hurry = std::mem::take(&mut d.hurry);
        match self.tuning.take() {
            Some(mut d) => {
                d.trip.stops = vec![(0, genre)];
                self.begin_growing(d, &set);
            }
            None => {
                let Some(mix) = &mut self.mixing.mix else { return };
                let from = mix.len();
                mix.extend(set.into_iter().map(|t| t.uri));
                if let Some(d) = &mut self.mixing.drift {
                    d.trip.stops.push((from, genre));
                }
                self.show_next();
                if hurry {
                    self.play_mix(from);
                }
            }
        }
        cx.notify();
    }

    /// Spotify found nothing for this genre, so another one gets its turn.
    fn nothing_there(&mut self, genre: usize, cx: &mut Context<Self>) {
        let Some(d) = self.drift_now() else { return };
        d.empty += 1;
        d.looking = None;
        if d.empty < TRIES {
            let mut been = d.trip.been();
            been.push(genre);
            let next = drift::next_stop(genre, &been, false, &mut rand::rng());
            self.look_up(next);
            return;
        }
        d.empty = 0;
        self.tuning = None;
        self.show_notice(NO_ANSWER.into(), cx);
    }

    /// The next stop gets ready as soon as the one before it begins.
    pub(super) fn drift_moved(&mut self) {
        let (Some(d), Some(mix)) = (&mut self.mixing.drift, &self.mixing.mix) else { return };
        let place = mix.place();
        if d.trip.stops.iter().any(|(from, _)| *from == place) {
            d.switches = d.switches.saturating_sub(1);
        }
        if d.trip.next(place).is_none() && d.looking.is_none() {
            self.plan_next();
        }
    }

    fn plan_next(&mut self) {
        let (Some(d), Some(mix)) = (&self.mixing.drift, &self.mixing.mix) else { return };
        let Some(now) = d.trip.genre(mix.place()) else { return };
        let far = d.switches >= RESTLESS;
        let next = if d.trip.stay { now } else { drift::next_stop(now, &d.trip.been(), far, &mut rand::rng()) };
        self.look_up(next);
    }

    /// Leaves out everything after the song that plays, and finds something new.
    fn replan(&mut self) {
        let (Some(d), Some(mix)) = (&mut self.mixing.drift, &mut self.mixing.mix) else { return };
        let place = mix.place();
        let gone: Vec<String> = mix.next(usize::MAX - place - 1).to_vec();
        d.played.retain(|u| !gone.contains(u));
        mix.cut(place);
        d.trip.cut(place);
        d.looking = None;
        self.show_next();
        self.plan_next();
    }

    /// Goes to the next stop right away.
    pub fn switch_it_up(&mut self) {
        let (Some(d), Some(mix)) = (&mut self.mixing.drift, &self.mixing.mix) else { return };
        d.switches += 2;
        d.trip.stay = false;
        match d.trip.next(mix.place()) {
            Some((from, _)) => self.play_mix(from),
            None => {
                d.hurry = true;
                if d.looking.is_none() {
                    self.plan_next();
                }
            }
        }
    }

    pub fn toggle_stay(&mut self) {
        let Some(d) = &mut self.mixing.drift else { return };
        d.trip.stay = !d.trip.stay;
        self.replan();
    }

    /// Someone turned the dial to a genre.
    pub fn drift_to(&mut self, genre: usize) {
        let genre = genre.min(genres().len() - 1);
        if self.tuning.is_some() || self.mixing.drift.is_none() {
            return self.drift(Some(genre));
        }
        let (Some(d), Some(mix)) = (&mut self.mixing.drift, &mut self.mixing.mix) else { return };
        mix.cut(mix.place());
        d.trip.cut(mix.place());
        (d.hurry, d.trip.stay) = (true, false);
        self.look_up(genre);
    }

    /// The slider from songs you know to new ones. The song that plays goes on.
    pub fn set_drift_new(&mut self, new: u8, settled: bool) {
        self.prefs.drift_new = Some(new.min(100));
        if settled {
            self.prefs.save();
            self.replan();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::backend::Msg;
    use engine::player::{Command, Entity, Event, Health, soloist::Update};
    use engine::start::Order;
    use engine::web_api::library::Named;
    use gpui::AppContext;

    fn songs(genre: usize, artists: &[String]) -> Vec<Track> {
        let one = |(i, artist): (usize, &String)| {
            let artist = artist.clone();
            (0..4).map(move |n| Track {
                uri: format!("spotify:track:{genre}-{i}-{n}-{artist}"),
                name: format!("{artist} {n}"),
                artists: vec![Named { name: artist.clone(), ..Default::default() }],
                duration_ms: 200_000,
                ..Default::default()
            })
        };
        artists.iter().enumerate().flat_map(one).collect()
    }

    struct Spotify {
        rx: async_channel::Receiver<Request>,
        orders: Vec<Order>,
        asked: Vec<(usize, Vec<String>)>,
        queued: Vec<String>,
    }

    impl Spotify {
        fn read(&mut self) {
            while let Ok(r) = self.rx.try_recv() {
                match r {
                    Request::PlayIn(o) => self.orders.push(o),
                    Request::DriftSongs { genre, artists } => self.asked.push((genre, artists)),
                    Request::Player(Command::AddToQueue { uri }) => self.queued.push(uri),
                    _ => {}
                }
            }
        }

        fn answer(&mut self, m: &mut Model, cx: &mut Context<Model>) {
            self.read();
            for (genre, artists) in std::mem::take(&mut self.asked) {
                m.handle(Msg::DriftSongs { genre, songs: songs(genre, &artists), last: false }, cx);
                m.handle(Msg::DriftSongs { genre, songs: Vec::new(), last: true }, cx);
            }
            self.read();
        }

        fn plays(&self, m: &mut Model, uri: &str, cx: &mut Context<Model>) {
            m.starting = None;
            let item = Some(Entity { uri: uri.into(), ..Default::default() });
            m.handle(Msg::Player(Update::Event(Event::TrackChanged { item })), cx);
        }
    }

    fn on(cx: &mut gpui::TestAppContext) -> (gpui::Entity<Model>, Spotify) {
        let (tx, rx) = async_channel::unbounded();
        let model = cx.new(|_| {
            let mut m = Model::new(tx);
            (m.playback.health, m.playback.logged_in, m.playback.is_active) = (Health::Running, Some(true), true);
            m
        });
        (model, Spotify { rx, orders: Vec::new(), asked: Vec::new(), queued: Vec::new() })
    }

    #[gpui::test]
    fn it_starts_plays_a_set_and_moves_along_the_dial(cx: &mut gpui::TestAppContext) {
        let (model, mut spotify) = on(cx);
        model.update(cx, |m, cx| {
            m.drift(Some(10));
            assert_eq!(m.dial(), Some(Dial { genre: 10, next: None, stay: false, tuning: true }));
            spotify.answer(m, cx);
            let order = spotify.orders.remove(0);
            assert!(order.mixed && order.uris.len() == A_SET && order.track == order.uris[0]);
            spotify.plays(m, &order.track, cx);
            spotify.answer(m, cx);
            let dial = m.dial().unwrap();
            assert!(!dial.tuning && dial.genre == 10 && dial.next.is_some_and(|n| n != 10));
            let coming = m.next_up();
            assert_eq!(coming.len(), 2 * A_SET - 1, "this set and the next one");
            assert!(coming.iter().all(|q| !q.item.name().is_empty()), "every song has a name");
            for q in &coming[..A_SET] {
                spotify.plays(m, &q.item.uri, cx);
                spotify.answer(m, cx);
            }
            let after = m.dial().unwrap();
            assert_eq!(Some(after.genre), dial.next);
            assert!(after.next.is_some() && !m.next_up().is_empty(), "it never runs out");
        });
    }

    #[gpui::test]
    fn its_buttons_do_what_they_say(cx: &mut gpui::TestAppContext) {
        let (model, mut spotify) = on(cx);
        model.update(cx, |m, cx| {
            m.drift(Some(30));
            spotify.answer(m, cx);
            let first = spotify.orders.remove(0).track;
            spotify.plays(m, &first, cx);
            spotify.answer(m, cx);
            let next = m.dial().unwrap().next.unwrap();
            m.switch_it_up();
            spotify.read();
            let to = spotify.orders.remove(0).track;
            assert!(to.starts_with(&format!("spotify:track:{next}-")), "{to} is not from the next stop");
            spotify.plays(m, &to, cx);
            spotify.answer(m, cx);
            assert_eq!(m.dial().unwrap().genre, next);
            m.toggle_stay();
            spotify.answer(m, cx);
            let dial = m.dial().unwrap();
            assert!(dial.stay && dial.next == Some(next), "it stays");
            assert!(m.next_up().iter().all(|q| q.item.uri.starts_with(&format!("spotify:track:{next}-"))));
            m.drift_to(5);
            spotify.answer(m, cx);
            assert!(spotify.orders.remove(0).track.starts_with("spotify:track:5-"));
            assert!(!m.dial().unwrap().stay);
        });
    }

    #[gpui::test]
    fn no_answer_is_told_once_and_other_music_ends_it(cx: &mut gpui::TestAppContext) {
        let (model, mut spotify) = on(cx);
        model.update(cx, |m, cx| {
            m.drift(None);
            for _ in 0..TRIES {
                spotify.read();
                let (genre, _) = spotify.asked.remove(0);
                m.handle(Msg::DriftSongs { genre, songs: Vec::new(), last: true }, cx);
            }
            spotify.read();
            assert!(spotify.asked.is_empty() && m.dial().is_none());
            assert_eq!(m.notice.take().as_deref(), Some(NO_ANSWER));
            m.drift(Some(3));
            spotify.answer(m, cx);
            let first = spotify.orders.remove(0).track;
            spotify.plays(m, &first, cx);
            assert!(m.dial().is_some());
            m.play_in(Some("spotify:album:x".into()), Vec::new(), "spotify:track:other".into());
            assert!(m.dial().is_none(), "another list ends it");
        });
    }
}
