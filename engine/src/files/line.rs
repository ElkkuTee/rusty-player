use std::collections::VecDeque;

use super::Song;
use crate::player::Repeat;

const BACK_WITHIN_MS: f64 = 3000.;

/// What plays now and what comes after it. The songs arrive in the order they play in.
#[derive(Default)]
pub struct Line {
    songs: Vec<Song>,
    at: usize,
    asked: VecDeque<Song>,
    extra: Option<Song>,
    pub repeat: Repeat,
}

impl Line {
    pub fn set(&mut self, songs: Vec<Song>, first: &str) {
        self.at = songs.iter().position(|s| s.uri == first).unwrap_or(0);
        (self.songs, self.extra) = (songs, None);
    }

    pub fn now(&self) -> Option<&Song> {
        self.extra.as_ref().or_else(|| self.songs.get(self.at))
    }

    /// The same songs in another order. The one that plays goes on.
    pub fn reorder(&mut self, songs: Vec<Song>) {
        let now = self.songs.get(self.at).map(|s| s.uri.clone()).unwrap_or_default();
        self.at = songs.iter().position(|s| s.uri == now).unwrap_or(0);
        self.songs = songs;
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
        if self.at + 1 < self.songs.len() {
            self.at += 1;
            return true;
        }
        if self.repeat == Repeat::Off || self.songs.is_empty() {
            return false;
        }
        self.at = 0;
        true
    }

    /// Whether another song follows by itself.
    pub fn goes_on(&self) -> bool {
        self.repeat != Repeat::Track && (!self.asked.is_empty() || self.at + 1 < self.songs.len() || self.repeat == Repeat::Context && !self.songs.is_empty())
    }

    /// Back to the start of the song, or to the one before when it only just began.
    pub fn back(&mut self, position_ms: f64) {
        if self.extra.take().is_some() || position_ms > BACK_WITHIN_MS {
            return;
        }
        self.at = self.at.saturating_sub(1);
    }

    pub fn upcoming(&self, most: usize) -> Vec<(bool, &Song)> {
        let rest = self.songs.iter().skip(self.at + 1);
        self.asked.iter().map(|s| (true, s)).chain(rest.map(|s| (false, s))).take(most).collect()
    }

    /// Songs that were taken off the list no longer play.
    pub fn forget(&mut self, uris: &[String]) {
        let gone = |s: &Song| uris.contains(&s.uri);
        let playing = self.now().map(|s| s.uri.clone());
        self.asked.retain(|s| !gone(s));
        self.extra.take_if(|s| gone(s));
        let before = self.songs.iter().take(self.at).filter(|s| !gone(s)).count();
        self.songs.retain(|s| !gone(s));
        self.at = before.min(self.songs.len().saturating_sub(1));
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
    fn the_last_song_has_nothing_after_it_unless_something_repeats() {
        let mut l = line("a b", "b");
        assert!(!l.goes_on());
        l.repeat = Repeat::Context;
        assert!(l.goes_on());
        l.repeat = Repeat::Track;
        l.ask(song("x"));
        assert!(!l.goes_on(), "one song plays again and again");
        l.repeat = Repeat::Off;
        assert!(l.goes_on(), "someone asked for a song");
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
    fn a_new_order_keeps_the_song_that_plays() {
        let mut l = line("a b c d", "b");
        l.ask(song("asked"));
        l.reorder(["b", "d", "a", "c"].map(song).into());
        assert_eq!((now(&l), after(&l)), ("b", vec!["asked", "d", "a", "c"]));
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
