use anyhow::Result;
use serde::{Deserialize, Serialize};

const LOOKUP: &str = "https://lrclib.net/api/get";
const WITHOUT_ALBUM: usize = 3;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Song {
    pub uri: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub seconds: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub at: Option<u64>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Looking,
    Missing,
    Failed,
    Lines(std::sync::Arc<Vec<Line>>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

fn stamp(text: &str) -> Option<u64> {
    let (minutes, seconds) = text.split_once(':')?;
    let (minutes, seconds): (u64, f64) = (minutes.parse().ok()?, seconds.parse().ok()?);
    (0. ..60.).contains(&seconds).then(|| minutes * 60_000 + (seconds * 1000.).round() as u64)
}

fn synced(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for raw in text.lines() {
        let (mut rest, mut stamps) = (raw.trim(), Vec::new());
        while let Some((at, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')).and_then(|(t, after)| Some((stamp(t)?, after))) {
            stamps.push(at);
            rest = after.trim_start();
        }
        lines.extend(stamps.into_iter().map(|at| Line { at: Some(at), text: rest.to_owned() }));
    }
    lines.sort_by_key(|l| l.at);
    lines
}

fn pick(answer: Answer) -> Option<Vec<Line>> {
    let timed = answer.synced_lyrics.map(|t| synced(&t)).filter(|l| !l.is_empty());
    timed.or_else(|| {
        let plain = answer.plain_lyrics.filter(|t| !t.trim().is_empty())?;
        Some(plain.lines().map(|l| Line { at: None, text: l.trim().to_owned() }).collect())
    })
}

pub async fn fetch(http: &reqwest::Client, song: &Song) -> Result<Option<Vec<Line>>> {
    let seconds = song.seconds.to_string();
    let query = [
        ("track_name", song.title.as_str()),
        ("artist_name", song.artist.as_str()),
        ("duration", seconds.as_str()),
        ("album_name", song.album.as_str()),
    ];
    for asked in [&query[..], &query[..WITHOUT_ALBUM]] {
        let res = http.get(LOOKUP).query(asked).send().await?;
        if res.status() != reqwest::StatusCode::NOT_FOUND {
            return Ok(pick(res.error_for_status()?.json().await?));
        }
    }
    Ok(None)
}

pub fn active(lines: &[Line], ms: u64) -> Option<usize> {
    lines.iter().rposition(|l| l.at.is_some_and(|at| at <= ms))
}

pub fn next_at(lines: &[Line], ms: u64) -> Option<u64> {
    lines.iter().filter_map(|l| l.at).find(|&at| at > ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_lines_are_read_in_order_and_repeats_are_spread_out() {
        let lines = synced("[ar:Someone]\n[00:05.50] second\n[00:01.00][01:02.25]first\n[00:09.00]\nno time");
        let got: Vec<_> = lines.iter().map(|l| (l.at.unwrap(), l.text.as_str())).collect();
        assert_eq!(got, [(1000, "first"), (5500, "second"), (9000, ""), (62250, "first")]);
    }

    #[test]
    fn the_active_line_follows_the_song() {
        let lines = synced("[00:01.00]a\n[00:05.00]b");
        assert_eq!([0, 1000, 4999, 5000, 90000].map(|ms| active(&lines, ms)), [None, Some(0), Some(0), Some(1), Some(1)]);
        assert_eq!([0, 1000, 5000].map(|ms| next_at(&lines, ms)), [Some(1000), Some(5000), None]);
    }

    #[test]
    fn plain_words_are_used_when_nothing_is_timed() {
        let answer = |synced: Option<&str>, plain: Option<&str>| Answer { synced_lyrics: synced.map(Into::into), plain_lyrics: plain.map(Into::into) };
        assert_eq!(pick(answer(Some("[00:01.00]a"), Some("b"))).unwrap()[0].at, Some(1000));
        let plain = pick(answer(Some(""), Some("one\n\ntwo"))).unwrap();
        assert_eq!(plain.iter().map(|l| (l.at, l.text.as_str())).collect::<Vec<_>>(), [(None, "one"), (None, ""), (None, "two")]);
        assert_eq!(active(&plain, 5000), None);
        assert!(pick(answer(None, Some("  "))).is_none());
    }

    #[test]
    fn broken_times_are_not_read_as_times() {
        for text in ["", "ar:x", "1:-2", "1:nan", "0:61", "a:10"] {
            assert_eq!(stamp(text), None, "{text}");
        }
    }
}
