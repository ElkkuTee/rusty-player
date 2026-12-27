use std::collections::VecDeque;

use rand::seq::SliceRandom as _;

use super::Song;
use crate::player::Repeat;

const BACK_WITHIN_MS: f64 = 3000.;

/// What plays now and what comes after it.
#[derive(Default)]
pub struct Line {
    songs: Vec<Song>,
    order: Vec<usize>,
    at: usize,
    asked: VecDeque<Song>,
    extra: Option<Song>,
    pub shuffle: bool,
    pub repeat: Repeat,
}

impl Line {
    pub fn set(&mut self, songs: Vec<Song>, first: &str) {
        self.at = songs.iter().position(|s| s.uri == first).unwrap_or(0);
        self.order = (0..songs.len()).collect();
        (self.songs, self.extra) = (songs, None);
        if self.shuffle {
            self.mix();
        }
    }

    pub fn now(&self) -> Option<&Song> {
        self.extra.as_ref().or_else(|| self.songs.get(*self.order.get(self.at)?))
    }

    /// The song that plays stays first, and the rest follow in any order.
    fn mix(&mut self) {
        if self.order.is_empty() {
            return;
        }
        let now = self.order.remove(self.at);
        self.order.shuffle(&mut rand::rng());
        self.order.insert(0, now);
        self.at = 0;
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if std::mem::replace(&mut self.shuffle, on) == on {
            return;
        }
        if on {
            self.mix();
        } else if let Some(&now) = self.order.get(self.at) {
            self.order = (0..self.songs.len()).collect();
            self.at = now;
        }
    }

    pub fn ask(&mut self, song: Song) {
        self.asked.push_back(song);
    }

    /// Moves on. False when nothing is left.
    pub fn next(&mut self, by_itself: bool) -> bool {
        if by_itself && self.repeat == Repeat::Track {
            return self.now().is_some();
        }
        self.extra = self.asked.pop_front();
        if self.extra.is_some() {
            return true;
        }
        if self.at + 1 < self.order.len() {
            self.at += 1;
            return true;
        }
        if self.repeat == Repeat::Off || self.order.is_empty() {
            return false;
        }
        self.at = 0;
        true
    }

    /// Back to the start of the song, or to the one before when it only just began.
    pub fn back(&mut self, position_ms: f64) {
        if self.extra.take().is_some() || position_ms > BACK_WITHIN_MS {
            return;
        }
        self.at = self.at.saturating_sub(1);
    }

    pub fn upcoming(&self, most: usize) -> Vec<(bool, &Song)> {
        let rest = self.order.iter().skip(self.at + 1).filter_map(|&i| self.songs.get(i));
        self.asked.iter().map(|s| (true, s)).chain(rest.map(|s| (false, s))).take(most).collect()
    }

    /// Songs that were taken off the list no longer play.
    pub fn forget(&mut self, uris: &[String]) {
        let gone = |s: &Song| uris.contains(&s.uri);
        let playing = self.now().map(|s| s.uri.clone());
        self.asked.retain(|s| !gone(s));
        self.extra.take_if(|s| gone(s));
        let before = self.order.iter().take(self.at).filter(|&&i| !gone(&self.songs[i])).count();
        let kept: Vec<usize> = (0..self.songs.len()).filter(|&i| !gone(&self.songs[i])).collect();
        self.order = self.order.iter().filter_map(|i| kept.binary_search(i).ok()).collect();
        self.songs.retain(|s| !gone(s));
        self.at = before.min(self.order.len().saturating_sub(1));
        debug_assert!(playing.is_none() || self.songs.is_empty() || self.now().is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(name: &str) -> Song {
        Song { uri: format!("file:{name}"), name: name.into(), ..Default::default() }
    }

    fn line(names: &str, first: &str) -> Line {
        let mut line = Line::default();
        line.set(names.split(' ').map(song).collect(), &format!("file:{first}"));
        line
    }

    fn now(line: &Line) -> &str {
        line.now().map_or("", |s| &s.name)
    }

    fn after(line: &Line) -> Vec<&str> {
        line.upcoming(100).into_iter().map(|(_, s)| s.name.as_str()).collect()
    }

    #[test]
    fn a_list_plays_on_from_the_clicked_song_and_stops_at_its_end() {
        let mut l = line("a b c", "b");
        assert_eq!((now(&l), after(&l)), ("b", vec!["c"]));
        assert!(l.next(true));
        assert_eq!(now(&l), "c");
        assert!(!l.next(true));
        l.repeat = Repeat::Context;
        assert!(l.next(true));
        assert_eq!(now(&l), "a");
    }

    #[test]
    fn repeating_one_song_ends_when_the_person_skips() {
        let mut l = line("a b", "a");
        l.repeat = Repeat::Track;
        assert!(l.next(true));
        assert_eq!(now(&l), "a");
        assert!(l.next(false));
        assert_eq!(now(&l), "b");
    }

    #[test]
    fn asked_songs_come_first_and_the_list_goes_on_after_them() {
        let mut l = line("a b", "a");
        l.ask(song("x"));
        assert_eq!(after(&l), ["x", "b"]);
        l.next(true);
        assert_eq!((now(&l), after(&l)), ("x", vec!["b"]));
        l.next(true);
        assert_eq!(now(&l), "b");
    }

    #[test]
    fn back_starts_the_song_again_or_goes_to_the_one_before() {
        let mut l = line("a b", "b");
        l.back(9000.);
        assert_eq!(now(&l), "b");
        l.back(500.);
        assert_eq!(now(&l), "a");
        l.back(500.);
        assert_eq!(now(&l), "a");
    }

    #[test]
    fn shuffle_keeps_the_song_plays_every_other_once_and_can_be_undone() {
        let mut l = line("a b c d e f", "c");
        l.set_shuffle(true);
        assert_eq!(now(&l), "c");
        let mut rest: Vec<_> = after(&l).into_iter().map(str::to_owned).collect();
        rest.sort();
        assert_eq!(rest, ["a", "b", "d", "e", "f"]);
        l.set_shuffle(false);
        assert_eq!((now(&l), after(&l)), ("c", vec!["d", "e", "f"]));
    }

    #[test]
    fn removed_songs_leave_the_line_and_the_rest_stay_in_place() {
        let mut l = line("a b c d", "c");
        l.forget(&["file:a".into(), "file:d".into()]);
        assert_eq!((now(&l), after(&l)), ("c", vec![]));
        l.forget(&["file:c".into()]);
        assert_eq!(now(&l), "b");
        l.forget(&["file:b".into()]);
        assert_eq!(now(&l), "");
    }
}
