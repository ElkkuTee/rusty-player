use std::collections::{BTreeSet, HashMap, HashSet};

use crate::web_api::library::Track;

const SAME_LENGTH_MS: u64 = 2500;

#[derive(Debug, Default, PartialEq)]
pub struct Removal {
    pub gone: Vec<String>,
    pub back: Vec<(usize, String)>,
}

pub fn removal(tracks: &[Track], rows: &BTreeSet<usize>) -> Removal {
    let mut seen = HashSet::new();
    let gone: Vec<String> = rows.iter().filter_map(|&i| tracks.get(i)).filter(|t| seen.insert(t.uri.as_str())).map(|t| t.uri.clone()).collect();
    let kept = tracks.iter().enumerate().filter(|(i, _)| !rows.contains(i)).map(|(_, t)| t);
    let back = kept.enumerate().filter(|(_, t)| seen.contains(t.uri.as_str())).map(|(at, t)| (at, t.uri.clone())).collect();
    Removal { gone, back }
}

pub fn doubles(tracks: &[Track]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut named: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (i, t) in tracks.iter().enumerate() {
        let artist = t.artists.first().map(|a| a.name.trim().to_lowercase()).unwrap_or_default();
        let known = named.entry((t.name.trim().to_lowercase(), artist)).or_default();
        let same = |g: &usize| {
            let first = &tracks[groups[*g][0]];
            first.uri == t.uri || first.duration_ms.abs_diff(t.duration_ms) <= SAME_LENGTH_MS
        };
        match known.iter().copied().find(|g| same(g)) {
            Some(g) => groups[g].push(i),
            None => {
                known.push(groups.len());
                groups.push(vec![i]);
            }
        }
    }
    groups.retain(|g| g.len() > 1);
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web_api::library::Named;

    fn song(uri: &str, name: &str, artist: &str, secs: u64) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: vec![Named { name: artist.into(), uri: String::new() }], duration_ms: secs * 1000, ..Default::default() }
    }

    #[test]
    fn the_same_song_from_another_album_is_a_double() {
        let list = [
            song("a", "Moon", "Ann", 200),
            song("b", "Rain", "Ann", 180),
            song("c", "moon ", "ANN", 201),
            song("d", "Moon", "Bo", 200),
            song("e", "Moon", "Ann", 320),
            song("b", "Rain", "Ann", 180),
            song("f", "Moon - Live", "Ann", 200),
            song("a", "Moon", "Ann", 200),
        ];
        assert_eq!(doubles(&list), [vec![0, 2, 7], vec![1, 5]]);
        assert!(doubles(&list[3..5]).is_empty());
    }

    fn after(tracks: &[Track], rows: &BTreeSet<usize>) -> Vec<String> {
        let plan = removal(tracks, rows);
        let mut left: Vec<String> = tracks.iter().map(|t| t.uri.clone()).filter(|u| !plan.gone.contains(u)).collect();
        for (at, uri) in plan.back {
            left.insert(at, uri);
        }
        left
    }

    #[test]
    fn a_copy_that_stays_goes_back_to_its_place() {
        let list: Vec<Track> = ["a", "b", "c", "a", "d", "b", "a"].map(|u| song(u, u, "", 1)).to_vec();
        for rows in [vec![], vec![1], vec![3], vec![3, 5, 6], vec![0, 3, 6], vec![0, 1], vec![0, 1, 2, 3, 4, 5, 6]] {
            let rows: BTreeSet<usize> = rows.into_iter().collect();
            let kept: Vec<&str> = list.iter().enumerate().filter(|(i, _)| !rows.contains(i)).map(|(_, t)| t.uri.as_str()).collect();
            assert_eq!(after(&list, &rows), kept, "{rows:?}");
        }
        assert!(removal(&list, &[2].into()).back.is_empty(), "a song that is in there once just goes");
    }
}
