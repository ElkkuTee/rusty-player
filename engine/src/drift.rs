//! Drift, our own DJ. It plays a few songs of one genre and then moves along a dial of genres to one that fits.
use std::collections::HashSet;
use std::sync::OnceLock;

use rand::Rng;
use rand::seq::{IndexedRandom as _, SliceRandom as _};
use serde::{Deserialize, Serialize};

use crate::web_api::library::Track;

/// Songs from one genre before the dial moves.
pub const A_SET: usize = 5;
/// Artists that are looked up for one stop. Each one is a question to Spotify.
pub const ASKED: usize = 6;
/// How far the dial moves by itself, and how far when someone wants something else.
const STEP: std::ops::RangeInclusive<usize> = 1..=3;
const JUMP: std::ops::RangeInclusive<usize> = 8..=24;
/// Stops that don't come back right away.
const REMEMBERED: usize = 12;

pub struct Genre {
    pub name: &'static str,
    pub artists: Vec<&'static str>,
}

/// The dial. Neighbours fit each other, and it goes around.
pub fn genres() -> &'static [Genre] {
    static DIAL: OnceLock<Vec<Genre>> = OnceLock::new();
    DIAL.get_or_init(|| {
        let lines = include_str!("../data/genres.txt").lines().filter(|l| !l.starts_with('#'));
        lines.filter_map(|l| l.split_once('|')).map(|(name, artists)| Genre { name: name.trim(), artists: artists.split(';').map(str::trim).collect() }).collect()
    })
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// What the person has in their library. It is only used to tell songs they know from new ones.
#[derive(Default)]
pub struct Known {
    songs: HashSet<String>,
    artists: HashSet<String>,
}

impl Known {
    pub fn of<'a>(songs: impl IntoIterator<Item = &'a Track>, artists: impl IntoIterator<Item = &'a str>) -> Self {
        let mut known = Self { artists: artists.into_iter().map(str::to_lowercase).collect(), ..Default::default() };
        for t in songs {
            known.songs.insert(t.uri.clone());
            known.artists.extend(t.artists.first().map(|a| a.name.to_lowercase()));
        }
        known
    }

    pub fn artist(&self, name: &str) -> bool {
        self.artists.contains(&name.to_lowercase())
    }

    pub fn song(&self, t: &Track) -> bool {
        self.songs.contains(&t.uri) || t.artists.iter().any(|a| self.artist(&a.name))
    }

    /// Where Drift begins: a genre whose artists the person has, or any of them.
    pub fn first_stop(&self, rng: &mut impl Rng) -> usize {
        let mut by: Vec<(usize, usize)> = genres().iter().enumerate().map(|(i, g)| (g.artists.iter().filter(|a| self.artist(a)).count(), i)).filter(|(n, _)| *n > 0).collect();
        by.sort_unstable_by(|a, b| b.cmp(a));
        by.truncate(4);
        by.choose(rng).map_or_else(|| rng.random_range(0..genres().len()), |&(_, i)| i)
    }
}

/// The next stop on the dial. It goes a little to either side, or far away for a real change.
pub fn next_stop(now: usize, been: &[usize], far: bool, rng: &mut impl Rng) -> usize {
    let all = genres().len();
    let lately = &been[been.len().saturating_sub(REMEMBERED)..];
    let steps = if far { JUMP } else { STEP };
    let sides = |step: usize| [(now + step) % all, (now + all - step) % all];
    let near: Vec<usize> = steps.flat_map(sides).filter(|g| *g != now && !lately.contains(g)).collect();
    let further = || (1..all).flat_map(sides).find(|g| *g != now && !lately.contains(g));
    near.choose(rng).copied().or_else(further).unwrap_or((now + 1) % all)
}

/// Which artists of the genre to look up. `new` is 0 for songs the person knows and 1 for new ones.
pub fn artists_for(genre: usize, known: &Known, new: f32, had: &[String], rng: &mut impl Rng) -> Vec<String> {
    let mut all: Vec<&str> = genres()[genre].artists.iter().copied().filter(|a| !had.iter().any(|h| same_name(h, a))).collect();
    all.shuffle(rng);
    all.sort_by_key(|a| known.artist(a) != (new < 0.5));
    let sure = (((new - 0.5).abs() * 2. * ASKED as f32).round() as usize).min(all.len());
    all[sure..].shuffle(rng);
    all.into_iter().take(ASKED).map(str::to_owned).collect()
}

/// What Spotify found for one artist, without songs by others that only mention them.
pub fn by_artist(artist: &str, found: Vec<Track>) -> Vec<Track> {
    found.into_iter().filter(|t| t.uri.starts_with("spotify:track:") && t.artists.iter().any(|a| same_name(&a.name, artist))).collect()
}

/// The songs of one stop: different artists, none that was on already, and as many known ones as the person wants.
pub fn a_set(songs: &[Track], known: &Known, new: f32, played: &HashSet<String>, rng: &mut impl Rng) -> Vec<Track> {
    let mut rest: Vec<&Track> = songs.iter().filter(|t| !played.contains(&t.uri)).collect();
    rest.shuffle(rng);
    let mut set: Vec<&Track> = Vec::new();
    while set.len() < A_SET && !rest.is_empty() {
        let wants_new = rng.random::<f32>() < new;
        let lead = |t: &Track| t.artists.first().map(|a| a.name.clone());
        let twice = |t: &Track| set.iter().any(|s| lead(s) == lead(t));
        let again = |t: &Track| set.iter().any(|s| same_name(&s.name, &t.name));
        let score = |t: &Track| (again(t), twice(t), known.song(t) == wants_new);
        let Some(best) = (0..rest.len()).min_by_key(|&i| score(rest[i])) else { break };
        let song = rest.swap_remove(best);
        if !again(song) {
            set.push(song);
        }
    }
    set.into_iter().cloned().collect()
}

/// The songs that were found for a genre, by artist. It stays on this device for a day.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub artists: Vec<(String, Vec<Track>)>,
}

impl Found {
    pub fn key(genre: usize) -> String {
        format!("drift-{}", genres()[genre].name)
    }

    pub fn asked(&self) -> Vec<String> {
        self.artists.iter().map(|(a, _)| a.clone()).collect()
    }

    pub fn songs(&self) -> Vec<Track> {
        self.artists.iter().flat_map(|(_, songs)| songs.iter().cloned()).collect()
    }
}

/// A round through the genres. The songs play from one long order, and this knows which genre each part is.
#[derive(Debug, Default, PartialEq)]
pub struct Trip {
    /// The place in the order where a stop begins, and its genre.
    pub stops: Vec<(usize, usize)>,
    pub stay: bool,
}

impl Trip {
    fn at(&self, place: usize) -> usize {
        self.stops.iter().rposition(|(from, _)| *from <= place).unwrap_or(0)
    }

    pub fn genre(&self, place: usize) -> Option<usize> {
        self.stops.get(self.at(place)).map(|s| s.1)
    }

    /// The stop after this one: where its songs begin, and its genre.
    pub fn next(&self, place: usize) -> Option<(usize, usize)> {
        self.stops.get(self.at(place) + 1).copied()
    }

    pub fn been(&self) -> Vec<usize> {
        self.stops.iter().map(|s| s.1).collect()
    }

    /// Forgets the stops after this one, for example when the person wants to stay.
    pub fn cut(&mut self, place: usize) {
        self.stops.truncate(self.at(place) + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web_api::library::Named;

    fn song(n: usize, artist: &str) -> Track {
        Track { uri: format!("spotify:track:{n}"), name: format!("Song {n}"), artists: vec![Named { name: artist.into(), ..Default::default() }], ..Default::default() }
    }

    #[test]
    fn the_dial_has_many_genres_with_enough_artists() {
        let all = genres();
        assert!(all.len() >= 60, "{} genres", all.len());
        let names: HashSet<String> = all.iter().map(|g| g.name.to_lowercase()).collect();
        assert_eq!(names.len(), all.len(), "a genre is on the dial twice");
        for g in all {
            assert!(g.name.chars().count() <= 18, "{} is too long for the dial", g.name);
            let artists: HashSet<String> = g.artists.iter().map(|a| a.to_lowercase()).collect();
            assert!(g.artists.len() >= 10 && artists.len() == g.artists.len() && !artists.contains(""), "{}", g.name);
        }
    }

    #[test]
    fn the_dial_moves_to_something_close_and_does_not_go_back_and_forth() {
        let (all, rng) = (genres().len(), &mut rand::rng());
        let apart = |a: usize, b: usize| a.abs_diff(b).min(all - a.abs_diff(b));
        for start in 0..all {
            let mut been = vec![start];
            for _ in 0..40 {
                let (now, far) = (*been.last().unwrap(), been.len() % 5 == 0);
                let next = next_stop(now, &been, far, rng);
                assert!(next < all && !been[been.len().saturating_sub(REMEMBERED)..].contains(&next));
                assert!(if far { apart(now, next) >= *JUMP.start() } else { apart(now, next) <= REMEMBERED }, "{now} to {next}, far {far}");
                been.push(next);
            }
        }
    }

    #[test]
    fn the_slider_goes_from_songs_you_know_to_new_ones() {
        let rng = &mut rand::rng();
        let songs: Vec<Track> = (0..80).map(|i| song(i, &format!("Artist {}", i % 16))).collect();
        let known = Known::of(songs.iter().filter(|t| t.uri.ends_with(['0', '2', '4', '6', '8'])).filter(|t| t.artists[0].name.len() == 8), []);
        let share = |new: f32, rng: &mut rand::rngs::ThreadRng| {
            let sets: Vec<Track> = (0..200).flat_map(|_| a_set(&songs, &known, new, &HashSet::new(), rng)).collect();
            sets.iter().filter(|t| known.song(t)).count() as f32 / sets.len() as f32
        };
        assert!(share(0., rng) > 0.95 && share(1., rng) < 0.05);
        assert!((0.3..0.7).contains(&share(0.5, rng)));
    }

    #[test]
    fn a_set_has_different_artists_and_nothing_that_was_on() {
        let rng = &mut rand::rng();
        let songs: Vec<Track> = (0..40).map(|i| song(i, &format!("Artist {}", i % 8))).collect();
        let played: HashSet<String> = songs[..20].iter().map(|t| t.uri.clone()).collect();
        for _ in 0..50 {
            let set = a_set(&songs, &Known::default(), 0.5, &played, rng);
            assert!(set.len() == A_SET && set.iter().all(|t| !played.contains(&t.uri)));
            assert_eq!(set.iter().map(|t| &t.artists[0].name).collect::<HashSet<_>>().len(), A_SET);
        }
        assert_eq!(a_set(&songs[..3], &Known::default(), 0.5, &HashSet::new(), rng).len(), 3, "a small genre plays what it has");
        assert!(a_set(&[], &Known::default(), 0.5, &HashSet::new(), rng).is_empty());
        let twins = [song(1, "A"), Track { uri: "spotify:track:9".into(), ..song(1, "A") }];
        assert_eq!(a_set(&twins, &Known::default(), 0.5, &HashSet::new(), rng).len(), 1, "the same song on two albums plays once");
    }

    #[test]
    fn known_artists_are_asked_first_only_when_wanted() {
        let rng = &mut rand::rng();
        let g = genres().iter().position(|g| g.name == "Metal").unwrap();
        let known = Known::of([], ["metallica", "GHOST"]);
        for _ in 0..30 {
            let mine = artists_for(g, &known, 0., &[], rng);
            assert!(mine.contains(&"Metallica".into()) && mine.contains(&"Ghost".into()));
            let new = artists_for(g, &known, 1., &[], rng);
            assert!(new.len() == ASKED && !new.contains(&"Metallica".into()));
            assert!(!artists_for(g, &known, 0., &["METALLICA".into()], rng).contains(&"Metallica".into()));
        }
        assert!(genres()[known.first_stop(rng)].artists.iter().any(|a| known.artist(a)));
        assert!(Known::default().first_stop(rng) < genres().len());
    }

    #[test]
    fn songs_that_only_mention_the_artist_are_left_out() {
        let found = vec![song(1, "Queen"), song(2, "Lady Gaga"), song(3, "QUEEN"), Track { uri: "spotify:local:x".into(), ..song(4, "Queen") }];
        assert_eq!(by_artist("Queen", found).len(), 2);
    }

    #[test]
    fn a_trip_knows_its_stops() {
        let mut trip = Trip { stops: vec![(0, 7), (5, 8), (10, 9)], stay: false };
        assert_eq!((trip.genre(0), trip.genre(4), trip.genre(5), trip.genre(30)), (Some(7), Some(7), Some(8), Some(9)));
        assert_eq!((trip.next(2), trip.next(12)), (Some((5, 8)), None));
        trip.cut(6);
        assert_eq!(trip.been(), [7, 8]);
        assert_eq!(Trip::default().genre(0), None);
    }
}
