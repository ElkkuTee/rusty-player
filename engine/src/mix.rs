//! The order a whole list plays in. Spotify only ever gets a part of it, and the app hands over the rest song by song.
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{OnceLock, mpsc};

use rand::Rng;
use rand::seq::SliceRandom as _;
use serde::{Deserialize, Serialize};

use crate::look::Shuffle;
use crate::web_api::library::Track;

/// Spotify takes this many songs at once.
pub const MOST: usize = 100;
/// A list that still loads starts with less, so the songs that arrive later get their chance too.
const FIRST: usize = 3;
const BEFORE: usize = 20;
/// How many lists remember what was already heard.
const LISTS: usize = 30;
/// Rediscover is not an exact order. A song may come this much of the list earlier or later.
const LOOSE: f32 = 0.12;

/// A short sign for an address, so ten thousand songs stay a small file.
fn sign(uri: &str) -> u32 {
    uri.bytes().fold(0x811c_9dc5, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

fn playable(t: &Track) -> bool {
    !t.uri.is_empty() && !t.uri.starts_with("spotify:local:")
}

/// Puts songs of one artist as far from each other as the list allows, in an order that is new every time.
fn spread(songs: &[&Track], rng: &mut impl Rng) -> Vec<String> {
    let mut by: HashMap<&str, Vec<&Track>> = HashMap::new();
    for t in songs {
        by.entry(t.artists.first().map_or("", |a| a.name.as_str())).or_default().push(t);
    }
    let mut groups: Vec<_> = by.into_iter().collect();
    // A map has its own order, which must not decide anything.
    groups.sort_unstable_by_key(|(name, _)| *name);
    let mut placed: Vec<(f32, &str, &str)> = Vec::with_capacity(songs.len());
    for (artist, mut group) in groups {
        group.shuffle(rng);
        let (step, start) = (1. / group.len() as f32, rng.random::<f32>());
        placed.extend(group.into_iter().enumerate().map(|(i, t)| ((i as f32 + start + (rng.random::<f32>() - 0.5) * 0.3) * step, artist, t.uri.as_str())));
    }
    placed.sort_by(|a, b| a.0.total_cmp(&b.0));
    for i in 1..placed.len() {
        if placed[i].1 == placed[i - 1].1
            && let Some(other) = (i + 1..placed.len().min(i + 30)).find(|&k| placed[k].1 != placed[i].1)
        {
            placed.swap(i, other);
        }
    }
    placed.into_iter().map(|(_, _, uri)| uri.to_owned()).collect()
}

fn arrange(tracks: &[&Track], mode: Shuffle, heard: &HashSet<u32>, rng: &mut impl Rng) -> Vec<String> {
    let plain = |songs: &[&Track]| songs.iter().map(|t| t.uri.clone()).collect::<Vec<_>>();
    let dated = tracks.iter().any(|t| !t.added.is_empty());
    match mode {
        Shuffle::Order => plain(tracks),
        Shuffle::Random => {
            let mut all = plain(tracks);
            all.shuffle(rng);
            all
        }
        Shuffle::Rediscover if dated => {
            let mut old = tracks.to_vec();
            // Songs that came all at once have the same date, and the list must not decide their order.
            old.shuffle(rng);
            old.sort_by(|a, b| a.added.cmp(&b.added));
            let n = old.len() as f32;
            let mut loose: Vec<(f32, &Track)> = old.into_iter().enumerate().map(|(i, t)| (i as f32 / n + rng.random::<f32>() * LOOSE, t)).collect();
            loose.sort_by(|a, b| a.0.total_cmp(&b.0));
            loose.into_iter().map(|(_, t)| t.uri.clone()).collect()
        }
        Shuffle::Fresh | Shuffle::Rediscover => {
            let (old, new): (Vec<&Track>, Vec<&Track>) = tracks.iter().partition(|t| heard.contains(&sign(&t.uri)));
            let mut all = spread(&new, rng);
            all.extend(spread(&old, rng));
            all
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Mix {
    pub list: Option<String>,
    pub mode: Shuffle,
    order: Vec<String>,
    at: usize,
    /// The part Spotify has. It plays that by itself.
    sent: Range<usize>,
    complete: bool,
}

#[derive(Debug, PartialEq)]
pub enum Seen {
    Same,
    Moved,
    Elsewhere,
}

impl Mix {
    /// `first` plays first and the rest follows. Without it, the order says what plays first.
    pub fn new(list: Option<String>, tracks: &[Track], complete: bool, mode: Shuffle, first: Option<&str>, heard: &HashSet<u32>) -> Option<Self> {
        let songs: Vec<&Track> = tracks.iter().filter(|t| playable(t)).collect();
        let mut order = arrange(&songs, mode, heard, &mut rand::rng());
        let mut at = 0;
        if let Some(first) = first.filter(|f| !f.is_empty()) {
            match order.iter().position(|u| u == first) {
                Some(found) if mode == Shuffle::Order => at = found,
                Some(found) => {
                    let song = order.remove(found);
                    order.insert(0, song);
                }
                None => order.insert(0, first.to_owned()),
            }
        }
        (!order.is_empty()).then_some(Self { list, mode, order, at, sent: 0..0, complete })
    }

    /// Every song, in the order they play in.
    pub fn all(&self) -> &[String] {
        &self.order
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn now(&self) -> &str {
        &self.order[self.at]
    }

    pub fn place(&self) -> usize {
        self.at
    }

    /// The songs to send to Spotify when the one at `from` starts.
    pub fn batch(&mut self, from: usize) -> Vec<String> {
        self.at = from.min(self.order.len() - 1);
        // Going back works inside the part that was sent, so a few songs from before go along.
        let start = self.at.saturating_sub(BEFORE);
        let most = if self.complete || self.mode == Shuffle::Order { MOST } else { self.at - start + FIRST };
        self.sent = start..self.order.len().min(start + most);
        self.order[self.sent.clone()].to_vec()
    }

    /// This song plays next, because Spotify already has it and can't give it back.
    pub fn then(&mut self, uri: &str) {
        let Some(found) = self.order.iter().position(|u| u == uri).filter(|i| *i != self.at) else { return };
        let song = self.order.remove(found);
        if found < self.at {
            self.at -= 1;
        }
        self.order.insert(self.at + 1, song);
    }

    /// Spotify plays something from another list from now on, so every next song has to be handed over.
    pub fn take_over(&mut self) {
        self.sent = self.at..self.at + 1;
    }

    /// The song to hand over, when Spotify has nothing left from this order.
    pub fn due(&self) -> Option<&str> {
        (self.at + 1 >= self.sent.end || self.at < self.sent.start).then(|| self.order.get(self.at + 1)).flatten().map(String::as_str)
    }

    pub fn is_last(&self) -> bool {
        self.at + 1 >= self.order.len()
    }

    /// True while Spotify itself still knows the songs up to there.
    pub fn sent(&self, place: usize) -> bool {
        self.sent.contains(&self.at) && self.sent.contains(&place)
    }

    /// Looks where the song that plays is. `same` knows songs that Spotify gave another address.
    pub fn see(&mut self, uri: &str, same: impl Fn(&str) -> bool) -> Seen {
        let is = |u: &String| u == uri || same(u);
        if is(&self.order[self.at]) {
            return Seen::Same;
        }
        // Spotify can only be at a song that it has, or at the one that was handed over.
        let end = self.sent.end.max(self.at + 2).min(self.order.len());
        let ahead = (self.at + 1..end).find(|&i| is(&self.order[i]));
        let back = || (self.at.saturating_sub(MOST)..self.at).rev().find(|&i| is(&self.order[i]));
        // In order, someone may have gone far away in the list on another device.
        let far = || self.order.iter().position(|u| u == uri).filter(|_| self.mode == Shuffle::Order);
        match ahead.or_else(back).or_else(far) {
            Some(found) => {
                self.at = found;
                Seen::Moved
            }
            None => Seen::Elsewhere,
        }
    }

    /// The app was closed and the music went on. True when this order still knows the song.
    pub fn pick_up(&mut self, uri: &str) -> bool {
        let Some(at) = self.order.iter().position(|u| u == uri) else { return false };
        self.at = at;
        self.take_over();
        true
    }

    /// The list starts again from the top, right after the song that plays.
    pub fn wrap(&mut self) {
        self.order.rotate_left(self.at);
        self.at = 0;
        self.take_over();
    }

    /// More songs after the last one.
    pub fn extend(&mut self, uris: impl IntoIterator<Item = String>) {
        self.order.extend(uris);
    }

    /// Drops what comes after that place. Spotify may still have it, so the next songs are handed over.
    pub fn cut(&mut self, place: usize) {
        self.order.truncate(place.max(self.at) + 1);
        if self.sent.end > self.order.len() {
            self.take_over();
        }
    }

    pub fn next(&self, most: usize) -> &[String] {
        let from = self.at + 1;
        &self.order[from.min(self.order.len())..self.order.len().min(from + most)]
    }

    /// The list changed or loaded further. What Spotify already has stays, and only the rest gets a new order.
    pub fn update(&mut self, tracks: &[Track], complete: bool, heard: &HashSet<u32>) -> bool {
        self.complete = complete;
        let songs: Vec<&Track> = tracks.iter().filter(|t| playable(t)).collect();
        let (mut known, mut wanted) = (HashMap::<&str, usize>::new(), HashMap::<&str, usize>::new());
        self.order.iter().for_each(|u| *known.entry(u).or_default() += 1);
        songs.iter().for_each(|t| *wanted.entry(&t.uri).or_default() += 1);
        if known == wanted {
            return false;
        }
        if self.mode == Shuffle::Order {
            let order: Vec<String> = songs.iter().map(|t| t.uri.clone()).collect();
            let Some(at) = order.iter().position(|u| *u == self.order[self.at]) else { return false };
            // New songs at the top only move the part Spotify has.
            let (before, after) = (self.at - self.sent.start.min(self.at), self.sent.end.max(self.at) - self.at);
            let sent = at.saturating_sub(before)..at + after;
            let kept = order.get(sent.clone()) == self.order.get(self.sent.clone());
            (self.order, self.at, self.sent) = (order, at, sent);
            if !kept {
                self.take_over();
            }
            return true;
        }
        let keep = self.sent.end.max(self.at + 1).min(self.order.len());
        let mut kept: HashMap<&str, usize> = HashMap::new();
        self.order[..keep].iter().for_each(|u| *kept.entry(u).or_default() += 1);
        let rest: Vec<&Track> = songs
            .into_iter()
            .filter(|t| match kept.get_mut(t.uri.as_str()) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    false
                }
                _ => true,
            })
            .collect();
        let rest = arrange(&rest, self.mode, heard, &mut rand::rng());
        self.order.truncate(keep);
        self.order.extend(rest);
        true
    }
}

/// What is left of each list for Fresh. It only knows signs of songs that were already on, and stays on this device.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Rounds {
    lists: Vec<(String, Vec<u32>)>,
}

const ROUNDS: &str = "shuffle.json";
const ORDER: &str = "order.json";

fn path(file: &str) -> Option<PathBuf> {
    if cfg!(any(test, feature = "testing")) { None } else { crate::system::app_dir().map(|d| d.join(file)) }
}

fn load<T: serde::de::DeserializeOwned>(file: &str) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path(file)?).ok()?).ok()
}

fn save(file: &str, what: &impl Serialize) {
    let (Some(path), Ok(bytes)) = (path(file), serde_json::to_vec(what)) else { return };
    let whole = path.with_extension("new");
    let _ = std::fs::write(&whole, bytes).and_then(|()| std::fs::rename(whole, path));
}

/// The order from the last time, if one was playing.
pub fn load_order() -> Option<Mix> {
    load::<Mix>(ORDER).filter(|m| m.at < m.order.len())
}

pub enum Kept {
    Order(Mix),
    Rounds(Rounds),
}

/// Saves it without holding anything up. A long list takes a moment to write.
pub fn keep(what: Kept) {
    static KEEPER: OnceLock<mpsc::Sender<Kept>> = OnceLock::new();
    if path(ORDER).is_none() {
        return;
    }
    let keeper = KEEPER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new().name("keeper".into()).spawn(move || {
            for what in rx {
                match what {
                    Kept::Order(mix) => save(ORDER, &mix),
                    Kept::Rounds(rounds) => save(ROUNDS, &rounds),
                }
            }
        });
        tx
    });
    let _ = keeper.send(what);
}

pub fn forget() {
    for file in [ROUNDS, ORDER].into_iter().filter_map(path) {
        let _ = std::fs::remove_file(file);
    }
}

impl Rounds {
    pub fn load() -> Self {
        load(ROUNDS).unwrap_or_default()
    }

    pub fn heard(&self, list: &str) -> HashSet<u32> {
        self.lists.iter().find(|(l, _)| l == list).map(|(_, songs)| songs.iter().copied().collect()).unwrap_or_default()
    }

    /// Notes that a song was on. When the whole list was, the next round starts with this song.
    pub fn note(&mut self, list: &str, uri: &str, all: &[Track]) {
        let mut songs = match self.lists.iter().position(|(l, _)| l == list) {
            Some(i) => self.lists.remove(i).1,
            None => Vec::new(),
        };
        let new = sign(uri);
        if !songs.contains(&new) {
            songs.push(new);
        }
        let known: HashSet<u32> = songs.iter().copied().collect();
        if all.iter().filter(|t| playable(t)).all(|t| known.contains(&sign(&t.uri))) {
            songs.clear();
        }
        self.lists.insert(0, (list.to_owned(), songs));
        self.lists.truncate(LISTS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web_api::library::Named;

    fn track(n: usize, artist: usize) -> Track {
        Track {
            uri: format!("t:{n}"),
            name: format!("Song {n}"),
            artists: vec![Named { name: format!("Artist {artist}"), ..Default::default() }],
            added: format!("20{:02}-01-01", n % 100),
            ..Default::default()
        }
    }

    fn list(n: usize) -> Vec<Track> {
        (0..n).map(|i| track(i, i % 7)).collect()
    }

    fn mix(n: usize, mode: Shuffle, first: Option<&str>) -> Mix {
        Mix::new(Some("list".into()), &list(n), true, mode, first, &HashSet::new()).unwrap()
    }

    fn sorted(mut uris: Vec<String>) -> Vec<String> {
        uris.sort();
        uris
    }

    #[test]
    fn every_way_plays_every_song_exactly_once() {
        for n in [1, 2, 3, 100, 101, 10_000] {
            for &mode in Shuffle::ALL {
                let m = mix(n, mode, None);
                assert_eq!(sorted(m.order.clone()), sorted(list(n).into_iter().map(|t| t.uri).collect()), "{n} songs, {mode:?}");
            }
        }
        assert!(Mix::new(None, &[], true, Shuffle::Fresh, None, &HashSet::new()).is_none(), "an empty list has nothing to play");
    }

    #[test]
    fn the_clicked_song_comes_first_and_in_order_keeps_its_place() {
        for mode in [Shuffle::Fresh, Shuffle::Random, Shuffle::Rediscover] {
            assert_eq!(mix(300, mode, Some("t:250")).now(), "t:250");
        }
        let m = mix(300, Shuffle::Order, Some("t:250"));
        assert_eq!((m.now(), m.place(), m.next(2)), ("t:250", 250, &["t:251".to_owned(), "t:252".to_owned()][..]));
    }

    #[test]
    fn a_mixed_list_reaches_far_beyond_the_first_hundred() {
        let first = mix(4000, Shuffle::Fresh, None).batch(0);
        let far = first.iter().filter(|u| u[2..].parse::<usize>().unwrap() >= 100).count();
        assert!(first.len() == MOST && far > 80, "{far} of {} come from the rest of the list", first.len());
        assert_ne!(mix(4000, Shuffle::Fresh, None).order, mix(4000, Shuffle::Fresh, None).order, "two mixes differ");
    }

    #[test]
    fn songs_of_one_artist_keep_apart() {
        for _ in 0..20 {
            let m = mix(350, Shuffle::Fresh, None);
            let by = |uri: &String| uri[2..].parse::<usize>().unwrap() % 7;
            let beside = m.order.windows(2).filter(|w| by(&w[0]) == by(&w[1])).count();
            assert!(beside <= 3, "{beside} neighbours by the same artist");
        }
        let one: Vec<Track> = (0..50).map(|i| track(i, 1)).collect();
        assert_eq!(Mix::new(None, &one, true, Shuffle::Fresh, None, &HashSet::new()).unwrap().len(), 50, "a list by one artist still plays");
    }

    #[test]
    fn rediscover_mixes_songs_that_were_added_together() {
        let same: Vec<Track> = (0..200).map(|i| Track { added: "2026-08-26".into(), ..track(i, 50) }).collect();
        let order = || Mix::new(None, &same, true, Shuffle::Rediscover, None, &HashSet::new()).unwrap().order;
        let early = order().iter().take(50).filter(|u| u[2..].parse::<usize>().unwrap() < 50).count();
        assert!(early < 35, "{early} of the first 50 are the first ones of the list");
    }

    #[test]
    fn rediscover_begins_with_what_was_added_long_ago() {
        let m = mix(1000, Shuffle::Rediscover, None);
        let year = |uri: &String| uri[2..].parse::<usize>().unwrap() % 100;
        let mean = |part: &[String]| part.iter().map(year).sum::<usize>() / part.len();
        assert!(mean(&m.order[..200]) < 25 && mean(&m.order[800..]) > 75);
        let album: Vec<Track> = list(40).into_iter().map(|t| Track { added: String::new(), ..t }).collect();
        assert_eq!(Mix::new(None, &album, true, Shuffle::Rediscover, None, &HashSet::new()).unwrap().len(), 40, "an album has no dates");
    }

    #[test]
    fn fresh_finishes_a_list_before_anything_comes_back() {
        let (all, mut rounds) = (list(30), Rounds::default());
        for i in 0..20 {
            rounds.note("list", &format!("t:{i}"), &all);
        }
        let saved: Rounds = serde_json::from_str(&serde_json::to_string(&rounds).unwrap()).unwrap();
        let m = Mix::new(None, &all, true, Shuffle::Fresh, None, &saved.heard("list")).unwrap();
        assert!(m.order[..10].iter().all(|u| u[2..].parse::<usize>().unwrap() >= 20), "{:?}", &m.order[..10]);
        (20..30).for_each(|i| rounds.note("list", &format!("t:{i}"), &all));
        assert!(rounds.heard("list").is_empty(), "a new round starts after the last song");
        assert!(rounds.heard("another").is_empty());
    }

    #[test]
    fn spotify_gets_a_part_and_the_rest_is_handed_over() {
        let mut m = mix(250, Shuffle::Random, None);
        assert_eq!(m.batch(0).len(), MOST);
        assert_eq!(m.due(), None);
        let last = m.order[99].clone();
        assert_eq!(m.see(&last, |_| false), Seen::Moved);
        let next = m.order[100].clone();
        assert_eq!(m.due(), Some(next.as_str()), "the last song Spotify has is on");
        assert_eq!(m.see(&next, |_| false), Seen::Moved);
        assert_eq!(m.due(), Some(m.order[101].clone().as_str()), "and so on until the end");
        let end = m.order[249].clone();
        assert_eq!(m.see(&end, |_| false), Seen::Elsewhere, "Spotify can't be there by itself");
        m.batch(249);
        assert!(m.due().is_none() && m.is_last());
        let part = m.batch(150);
        assert_eq!((part.len(), part[BEFORE].as_str()), (MOST, m.now()), "songs from before go along, so going back works");
        assert!(m.sent(160) && !m.sent(249));
    }

    #[test]
    fn songs_from_the_queue_do_not_move_the_order() {
        let mut m = mix(10, Shuffle::Order, None);
        m.batch(0);
        assert_eq!(m.see("t:3", |_| false), Seen::Moved);
        assert_eq!(m.see("t:from-the-queue", |_| false), Seen::Elsewhere);
        assert_eq!(m.place(), 3);
        assert_eq!(m.see("t:another-address", |u| u == "t:4"), Seen::Moved);
        assert_eq!(m.place(), 4);
        assert_eq!(m.see("t:2", |_| false), Seen::Moved);
        assert_eq!(m.place(), 2, "going back works");
    }

    #[test]
    fn the_same_song_twice_moves_on_instead_of_back() {
        let twice = [track(1, 1), track(2, 1), track(1, 1), track(3, 1)];
        let mut m = Mix::new(None, &twice, true, Shuffle::Order, None, &HashSet::new()).unwrap();
        m.see("t:2", |_| false);
        m.see("t:1", |_| false);
        assert_eq!((m.place(), m.next(9)), (2, &["t:3".to_owned()][..]));
        let mixed = Mix::new(None, &twice, true, Shuffle::Fresh, Some("t:1"), &HashSet::new()).unwrap();
        assert_eq!(mixed.len(), 4);
        assert_eq!(mixed.now(), "t:1");
    }

    #[test]
    fn a_list_that_still_loads_starts_small_and_mixes_the_rest_in() {
        let all = list(500);
        let mut m = Mix::new(None, &all[..50], false, Shuffle::Fresh, None, &HashSet::new()).unwrap();
        let sent = m.batch(0);
        assert_eq!(sent.len(), FIRST);
        assert!(m.update(&all, true, &HashSet::new()));
        assert_eq!(m.order[..FIRST], sent[..], "what Spotify has stays");
        assert_eq!(sorted(m.order.clone()), sorted(all.iter().map(|t| t.uri.clone()).collect()));
        assert!(m.order[FIRST..100].iter().filter(|u| u[2..].parse::<usize>().unwrap() >= 50).count() > 60);
        assert!(!m.update(&all, true, &HashSet::new()), "nothing changes without news");
    }

    #[test]
    fn added_and_removed_songs_count_while_it_plays() {
        let all = list(200);
        for &mode in Shuffle::ALL {
            let mut m = Mix::new(None, &all[..199], true, mode, Some("t:5"), &HashSet::new()).unwrap();
            m.batch(m.place());
            let fewer: Vec<Track> = all.iter().filter(|t| t.uri != "t:198").cloned().collect();
            let had = m.sent.end > m.order.iter().position(|u| u == "t:198").unwrap();
            m.update(&fewer, true, &HashSet::new());
            assert_eq!(m.now(), "t:5");
            assert!(m.order.contains(&"t:199".to_owned()), "{mode:?}");
            assert!(had || !m.order.contains(&"t:198".to_owned()), "{mode:?}");
        }
    }

    #[test]
    fn a_list_in_order_goes_on_past_the_first_hundred_and_around() {
        let mut m = mix(500, Shuffle::Order, Some("t:300"));
        let part = m.batch(m.place());
        assert_eq!((part[0].as_str(), part.len(), m.place()), ("t:280", MOST, 300));
        let mut more = vec![track(900, 1)];
        more.extend(list(500));
        assert!(m.update(&more, true, &HashSet::new()));
        assert_eq!((m.now(), m.place(), m.sent(302)), ("t:300", 301, true), "a new song at the top moves nothing");
        more.remove(303);
        m.update(&more, true, &HashSet::new());
        assert_eq!((m.now(), m.due()), ("t:300", Some("t:301")));
        assert!(m.see("t:499", |_| false) == Seen::Moved && m.is_last());
        m.wrap();
        assert_eq!((m.now(), m.due()), ("t:499", Some("t:900")));
    }

    #[test]
    fn an_order_goes_on_after_the_app_was_closed() {
        let m = mix(800, Shuffle::Random, None);
        let mut saved: Mix = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(saved, m);
        assert!(saved.pick_up(&m.order[400]) && !saved.pick_up("t:other"));
        assert_eq!(saved.due(), Some(m.order[401].as_str()));
    }

    #[test]
    fn turning_it_on_hands_over_the_very_next_song() {
        let mut m = mix(20, Shuffle::Fresh, Some("t:4"));
        m.take_over();
        assert_eq!(m.due(), Some(m.next(1)[0].as_str()));
        assert!(!m.sent(1));
    }

    #[test]
    fn an_order_can_grow_and_be_cut_while_it_plays() {
        let mut m = mix(5, Shuffle::Order, None);
        m.batch(0);
        m.extend(["t:a".to_owned(), "t:b".to_owned()]);
        m.see("t:4", |_| false);
        assert_eq!(m.due(), Some("t:a"), "new songs are handed over after the ones Spotify has");
        m.cut(4);
        assert!(m.due().is_none() && m.sent(4));
        m.see("t:2", |_| false);
        m.cut(2);
        m.extend(["t:c".to_owned()]);
        assert_eq!((m.len(), m.due()), (4, Some("t:c")), "Spotify still has the old ones, so the new one goes first");
    }

    #[test]
    fn only_songs_spotify_can_play_go_along() {
        let odd = [track(1, 1), Track { uri: "spotify:local:x".into(), ..Default::default() }, Track::default()];
        assert_eq!(Mix::new(None, &odd, true, Shuffle::Order, None, &HashSet::new()).unwrap().len(), 1);
    }
}
