//! The person's own music files. They play inside the app and need no Spotify account.
pub mod line;
pub mod player;
mod tags;

use std::collections::HashSet;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::player::{Cover, Decorations, Entity, EntityPlayback, Identity, Related, VisualIdentity};
use crate::web_api::library::{Card, Header, Named, PageData, Track};

/// Every song, album, artist and cover of the person's own music has an address that starts with this.
pub const SCHEME: &str = "file:";
pub const ALL: &str = "file:all";
const COVER: &str = "file:cover:";
const ALBUM: &str = "file:album:";
const ARTIST: &str = "file:artist:";
pub const KINDS: [&str; 7] = ["mp3", "flac", "m4a", "mp4", "ogg", "oga", "wav"];
const LIST_FILE: &str = "files.json";
const HIDDEN_FILE: &str = "files-hidden.json";
/// After so many new songs, the list shows what was found so far.
const AT_ONCE: usize = 25;
const SAMPLE: u64 = 64 * 1024;
const DEEPEST: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub uri: String,
    pub path: PathBuf,
    pub name: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub number: u32,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub added: String,
    /// The app found it on the phone by itself, and the file isn't the app's.
    #[serde(default)]
    pub found: bool,
}

pub fn is_file(uri: &str) -> bool {
    uri.starts_with(SCHEME)
}

fn album_uri(song: &Song) -> String {
    format!("{ALBUM}{}", song.album)
}

fn artist_uri(song: &Song) -> String {
    format!("{ARTIST}{}", song.artist)
}

impl Song {
    pub fn track(&self) -> Track {
        Track {
            uri: self.uri.clone(),
            name: self.name.clone(),
            artists: if self.artist.is_empty() { Vec::new() } else { vec![Named { name: self.artist.clone(), uri: artist_uri(self) }] },
            album: (!self.album.is_empty()).then(|| Named { name: self.album.clone(), uri: album_uri(self) }),
            duration_ms: self.duration_ms,
            cover: self.cover.clone(),
            art: self.cover.clone(),
            added: self.added.clone(),
        }
    }

    /// The song the way the player bar, the lyrics and the queue know songs.
    pub fn entity(&self) -> Entity {
        let named = |uri: String, name: &str| Related {
            entity: Some(Entity { uri, decorations: Decorations { identity: Some(Identity { name: name.to_owned() }), ..Default::default() }, ..Default::default() }),
        };
        Entity {
            uri: self.uri.clone(),
            entity_type: "track".into(),
            decorations: Decorations {
                identity: Some(Identity { name: self.name.clone() }),
                visual_identity: self.cover.clone().map(|url| VisualIdentity { cover: vec![Cover { size: "large".into(), url }] }),
                creators: if self.artist.is_empty() { Vec::new() } else { vec![named(artist_uri(self), &self.artist)] },
                parent: (!self.album.is_empty()).then(|| Box::new(named(album_uri(self), &self.album))),
                playback: Some(EntityPlayback { duration_ms: self.duration_ms as f64 }),
            },
        }
    }
}

/// The songs with these addresses, in that order.
pub fn pick(songs: &[Song], uris: &[String]) -> Vec<Song> {
    let known: std::collections::HashMap<&str, &Song> = songs.iter().map(|s| (s.uri.as_str(), s)).collect();
    uris.iter().filter_map(|u| known.get(u.as_str()).map(|s| (*s).clone())).collect()
}

/// Which songs of the list a page shows.
fn on_page<'a>(songs: &'a [Song], page: &str) -> Vec<&'a Song> {
    if let Some(album) = page.strip_prefix(ALBUM) {
        let mut found: Vec<_> = songs.iter().filter(|s| s.album == album).collect();
        found.sort_by_key(|s| s.number);
        found
    } else if let Some(artist) = page.strip_prefix(ARTIST) {
        let mut found: Vec<_> = songs.iter().filter(|s| s.artist == artist).collect();
        found.sort_by_key(|s| (s.album.to_lowercase(), s.number));
        found
    } else {
        songs.iter().collect()
    }
}

pub fn count(songs: usize) -> String {
    format!("{songs} song{}", if songs == 1 { "" } else { "s" })
}

pub fn page(songs: &[Song], page: &str) -> PageData {
    let shown = on_page(songs, page);
    let (kind, title) = match page.strip_prefix(ALBUM).map(|n| ("Album", n)).or(page.strip_prefix(ARTIST).map(|n| ("Artist", n))) {
        Some((kind, name)) => (kind, name.to_owned()),
        None => ("Your music", "Your files".to_owned()),
    };
    let artist = shown.first().map(|s| s.artist.as_str()).filter(|a| kind == "Album" && !a.is_empty() && shown.iter().all(|s| s.artist == *a));
    let meta = artist.map(|a| format!("{a} · ")).unwrap_or_default() + &count(shown.len());
    PageData {
        header: Header {
            uri: page.to_owned(),
            kind: kind.into(),
            title,
            meta,
            image: shown.iter().find_map(|s| s.cover.clone()),
            ..Default::default()
        },
        tracks: shown.into_iter().map(Song::track).collect(),
        shelves: Vec::new(),
        complete: true,
    }
}

fn cards(songs: &[Song], name: impl Fn(&Song) -> &str, uri: impl Fn(&Song) -> String, subtitle: impl Fn(&[&Song]) -> String) -> Vec<Card> {
    let mut groups: std::collections::BTreeMap<(String, &str), Vec<&Song>> = Default::default();
    for song in songs.iter().filter(|s| !name(s).is_empty()) {
        groups.entry((name(song).to_lowercase(), name(song))).or_default().push(song);
    }
    let card = |((_, name), inside): ((String, &str), Vec<&Song>)| {
        let cover = inside.iter().find_map(|s| s.cover.clone());
        Card { uri: uri(inside[0]), name: name.to_owned(), subtitle: subtitle(&inside), image: cover.clone(), thumb: cover, ..Default::default() }
    };
    groups.into_iter().map(card).collect()
}

pub fn albums(songs: &[Song]) -> Vec<Card> {
    let by = |inside: &[&Song]| {
        let first = &inside[0].artist;
        if inside.iter().all(|s| s.artist == *first) { first.clone() } else { "Various artists".into() }
    };
    cards(songs, |s| &s.album, album_uri, by)
}

pub fn artists(songs: &[Song]) -> Vec<Card> {
    let mut found = cards(songs, |s| &s.artist, artist_uri, |inside| count(inside.len()));
    found.iter_mut().for_each(|c| c.round = true);
    found
}

/// The list of files as the app keeps it. Clones share the same list.
#[derive(Clone, Default)]
pub struct Shelf {
    songs: Arc<Mutex<Vec<Song>>>,
    /// Found songs that were taken off the list, so they don't come back.
    hidden: Arc<Mutex<Vec<String>>>,
    /// Files that give no new song: doubles, removed ones and those that can't be read. Looked at once until the app closes.
    passed: Arc<Mutex<HashSet<PathBuf>>>,
}

pub struct Added {
    pub new: usize,
    pub unreadable: usize,
}

fn kept(name: &str) -> Option<PathBuf> {
    if cfg!(any(test, feature = "testing")) { None } else { crate::system::app_dir().map(|d| d.join(name)) }
}

fn read_list<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    kept(name).and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_list<T: Serialize>(name: &str, list: &T) {
    let Some(path) = kept(name) else { return };
    if let Ok(bytes) = serde_json::to_vec(list) {
        let whole = path.with_extension("new");
        let _ = path.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(&whole, bytes).and_then(|()| std::fs::rename(whole, path));
    }
}

/// Where the app's own copies of picked files are.
pub fn music_dir() -> Option<PathBuf> {
    crate::system::app_dir().map(|d| d.join("music"))
}

fn is_own_copy(path: &Path) -> bool {
    music_dir().is_some_and(|own| path.starts_with(own))
}

pub fn covers_dir() -> Option<PathBuf> {
    crate::system::app_dir().map(|d| d.join("covers"))
}

/// A phone lends a picked file only for a moment, so there the app keeps its own copy.
fn own_copy(picked: &Path, uri: &str) -> Option<PathBuf> {
    if !crate::MOBILE {
        return Some(picked.to_owned());
    }
    let dir = music_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    let to = dir.join(uri.strip_prefix(SCHEME)?).with_extension(picked.extension()?);
    if std::fs::rename(picked, &to).is_err() {
        std::fs::copy(picked, &to).ok()?;
        let _ = std::fs::remove_file(picked);
    }
    Some(to)
}

/// Android's file picker leaves copies in a folder of their own, also of songs that were known already.
fn drop_import(picked: &Path) {
    let folder = picked.parent().filter(|d| crate::MOBILE && d.file_name().is_some_and(|n| n.to_string_lossy().starts_with("gpui-import-")));
    if let Some(folder) = folder {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// The same recording keeps its address when it is moved, renamed or added twice.
fn address(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut hash = Sha256::new();
    hash.update(size.to_le_bytes());
    let mut part = Vec::new();
    (&mut file).take(SAMPLE).read_to_end(&mut part)?;
    hash.update(&part);
    if size > 2 * SAMPLE {
        // The middle, because files of one album often start and end alike.
        file.seek(SeekFrom::Start(size / 2))?;
        part.clear();
        file.take(SAMPLE).read_to_end(&mut part)?;
        hash.update(&part);
    }
    Ok(format!("{SCHEME}{}", hash.finalize()[..12].iter().map(|b| format!("{b:02x}")).collect::<String>()))
}

fn is_music(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| KINDS.iter().any(|k| k.eq_ignore_ascii_case(e)))
}

fn music_in(path: &Path, deep: usize, found: &mut Vec<PathBuf>) {
    if path.is_file() {
        found.extend(is_music(path).then(|| path.to_owned()));
        return;
    }
    if deep == 0 {
        return;
    }
    let mut inside: Vec<_> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect();
    inside.sort();
    for path in inside {
        music_in(&path, deep - 1, found);
    }
}

fn today() -> String {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64;
    date(days)
}

/// Days since 1970 as year-month-day (Howard Hinnant's civil_from_days).
fn date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{month:02}-{day:02}", yoe + era * 400 + i64::from(month <= 2))
}

impl Shelf {
    pub fn open() -> Self {
        Self { songs: Arc::new(Mutex::new(read_list(LIST_FILE))), hidden: Arc::new(Mutex::new(read_list(HIDDEN_FILE))), passed: Default::default() }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Song>> {
        self.songs.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn songs(&self) -> Vec<Song> {
        self.lock().clone()
    }

    fn save(&self) {
        write_list(LIST_FILE, &*self.lock());
    }

    /// False when the song is on the list already.
    fn put(&self, song: Song) -> bool {
        let mut songs = self.lock();
        let new = songs.iter().all(|s| s.uri != song.uri);
        if new {
            songs.push(song);
        }
        new
    }

    /// A cover, read from its song again when the saved one was cleared.
    pub fn cover(&self, url: &str) -> Option<Vec<u8>> {
        read_cover(url).or_else(|| {
            let path = self.lock().iter().find(|s| s.cover.as_deref() == Some(url))?.path.clone();
            tags::read(&path, covers_dir().as_deref())?;
            read_cover(url)
        })
    }

    fn hidden(&self) -> MutexGuard<'_, Vec<String>> {
        self.hidden.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn passed(&self) -> MutexGuard<'_, HashSet<PathBuf>> {
        self.passed.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Reads a found file, unless it gives no new song.
    fn read_found(&self, path: &Path) -> Option<Song> {
        let uri = address(path).ok()?;
        // One lock after the other: `remove` holds the songs while it takes the hidden ones.
        let hidden = self.hidden().contains(&uri);
        if hidden || self.lock().iter().any(|s| s.uri == uri) {
            return None;
        }
        let song = tags::read(path, covers_dir().as_deref())?;
        Some(Song { uri, path: path.to_owned(), added: today(), found: true, ..song })
    }

    /// Brings the list up to date with the music that is on the phone now. The files stay where they are.
    /// Gives the number of new songs, or nothing when all is as it was. Slow, so never on the window's thread:
    /// `so_far` is called now and then with the list up to there.
    pub fn find(&self, there: &[PathBuf], so_far: impl Fn(Vec<Song>)) -> Option<usize> {
        let before = self.lock().len();
        self.lock().retain(|s| !s.found || s.path.is_file());
        let gone = before - self.lock().len();
        if gone > 0 {
            // A double may take the place of a song that is gone.
            self.passed().clear();
        }
        let mut known = self.passed().clone();
        known.extend(self.lock().iter().map(|s| s.path.clone()));
        let mut new = 0;
        for path in there.iter().filter(|p| is_music(p) && !known.contains(*p)) {
            if !self.read_found(path).is_some_and(|song| self.put(song)) {
                self.passed().insert(path.clone());
                continue;
            }
            new += 1;
            if new % AT_ONCE == 0 {
                self.save();
                so_far(self.songs());
            }
        }
        (new + gone > 0).then(|| {
            self.save();
            new
        })
    }

    /// Lets the app find songs again that were taken off the list.
    pub fn show_hidden(&self) {
        self.hidden().clear();
        self.passed().clear();
        write_list(HIDDEN_FILE, &*self.hidden());
    }

    /// Files and folders. Slow, so never on the window's thread.
    pub fn add(&self, picked: &[PathBuf]) -> Added {
        let mut found = Vec::new();
        for path in picked {
            music_in(path, DEEPEST, &mut found);
        }
        let mut added = Added { new: 0, unreadable: picked.iter().filter(|p| p.is_file() && !is_music(p)).count() };
        for path in found {
            let Ok(uri) = address(&path) else {
                added.unreadable += 1;
                continue;
            };
            if let Some(known) = self.lock().iter_mut().find(|s| s.uri == uri) {
                if (known.found || !known.path.is_file())
                    && let Some(kept) = own_copy(&path, &uri)
                {
                    (known.path, known.found) = (kept, false);
                }
                continue;
            }
            let read = tags::read(&path, covers_dir().as_deref());
            let Some((mut song, kept)) = read.and_then(|song| Some((song, own_copy(&path, &uri)?))) else {
                added.unreadable += 1;
                continue;
            };
            (song.uri, song.path, song.added) = (uri, kept, today());
            added.new += usize::from(self.put(song));
        }
        self.save();
        picked.iter().for_each(|p| drop_import(p));
        added
    }

    /// Takes songs off the list. The files themselves stay, except the app's own copies on a phone.
    pub fn remove(&self, uris: &[String]) {
        self.lock().retain(|s| {
            let stays = !uris.contains(&s.uri);
            if !stays && s.found {
                self.hidden().push(s.uri.clone());
            } else if !stays && is_own_copy(&s.path) {
                let _ = std::fs::remove_file(&s.path);
            }
            stays
        });
        write_list(HIDDEN_FILE, &*self.hidden());
        self.save();
    }

    pub fn clear(&self) {
        let all: Vec<String> = self.lock().iter().map(|s| s.uri.clone()).collect();
        self.remove(&all);
        self.show_hidden();
        if let Some(dir) = covers_dir() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

#[cfg(target_os = "android")]
pub fn cover_path(url: &str) -> Option<PathBuf> {
    Some(covers_dir()?.join(format!("{}.jpg", url.strip_prefix(COVER)?)))
}

fn read_cover(url: &str) -> Option<Vec<u8>> {
    let name = url.strip_prefix(COVER).filter(|n| n.bytes().all(|b| b.is_ascii_hexdigit()))?;
    std::fs::read(covers_dir()?.join(format!("{name}.jpg"))).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(name: &str, artist: &str, album: &str, number: u32) -> Song {
        Song { uri: format!("{SCHEME}{name}"), name: name.into(), artist: artist.into(), album: album.into(), number, duration_ms: 1000, ..Default::default() }
    }

    fn list() -> Vec<Song> {
        vec![song("b2", "Ada", "Blue", 2), song("x", "", "", 0), song("b1", "Ada", "Blue", 1), song("m", "Bo", "Mixed", 1), song("n", "Ada", "Mixed", 2)]
    }

    #[test]
    fn pages_show_all_songs_an_album_in_its_order_or_an_artist() {
        let names = |of: &str| page(&list(), of).tracks.into_iter().map(|t| t.name).collect::<Vec<_>>();
        assert_eq!(names(ALL), ["b2", "x", "b1", "m", "n"]);
        assert_eq!(names("file:album:Blue"), ["b1", "b2"]);
        assert_eq!(names("file:artist:Ada"), ["b1", "b2", "n"]);
        assert_eq!(page(&list(), "file:album:Blue").header.meta, "Ada · 2 songs");
        assert_eq!(page(&list(), "file:album:Mixed").header.meta, "2 songs");
    }

    #[test]
    fn albums_and_artists_are_grouped_and_lead_to_their_page() {
        let shown = |cards: Vec<Card>| cards.into_iter().map(|c| (c.name, c.subtitle, c.uri)).collect::<Vec<_>>();
        let own = |a: &str, b: &str, c: &str| (a.to_owned(), b.to_owned(), c.to_owned());
        assert_eq!(shown(albums(&list())), [own("Blue", "Ada", "file:album:Blue"), own("Mixed", "Various artists", "file:album:Mixed")]);
        assert_eq!(shown(artists(&list())), [own("Ada", "3 songs", "file:artist:Ada"), own("Bo", "1 song", "file:artist:Bo")]);
    }

    #[test]
    fn a_song_reads_the_same_in_the_player_as_in_a_list() {
        let (song, bare) = (song("n", "Ada", "Blue", 1), song("x", "", "", 0));
        let entity = song.entity();
        assert_eq!((entity.name(), entity.artists().as_str(), entity.album(), entity.duration_ms()), ("n", "Ada", "Blue", 1000.));
        assert_eq!((bare.entity().artists().as_str(), bare.track().artist_line().as_str()), ("", ""));
    }

    #[test]
    fn dates_come_out_right() {
        assert_eq!([date(0), date(19_782), date(20_814)], ["1970-01-01", "2024-02-29", "2026-12-27"]);
    }

    #[test]
    fn folders_are_searched_and_doubles_and_other_files_are_left_out() {
        let dir = std::env::temp_dir().join(format!("rusty-player-files-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("inner")).unwrap();
        let tone = tags::tests::tone(0.3, 440.);
        std::fs::write(dir.join("one.wav"), &tone).unwrap();
        std::fs::write(dir.join("inner/same.WAV"), &tone).unwrap();
        std::fs::write(dir.join("inner/two.wav"), tags::tests::tone(0.3, 550.)).unwrap();
        std::fs::write(dir.join("broken.mp3"), b"not music").unwrap();
        std::fs::write(dir.join("notes.txt"), b"text").unwrap();
        let shelf = Shelf::default();
        let added = shelf.add(std::slice::from_ref(&dir));
        assert_eq!((added.new, added.unreadable), (2, 1));
        let songs = shelf.songs();
        assert_eq!(songs.iter().map(|s| s.duration_ms).collect::<Vec<_>>(), [300, 300]);
        assert_eq!(shelf.add(&[dir.join("one.wav"), dir.join("notes.txt")]).new, 0);
        shelf.remove(&[songs[0].uri.clone()]);
        assert_eq!(shelf.songs(), [songs[1].clone()]);
        assert!(songs[0].path.is_file(), "the person's file is never deleted");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn found_music_follows_the_phone_and_stays_away_when_it_was_removed() {
        let dir = std::env::temp_dir().join(format!("rusty-player-found-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let there = ["a.wav", "b.wav", "c.wav", "a again.wav", "broken.mp3", "cover.jpg"].map(|n| dir.join(n));
        for (i, path) in there.iter().enumerate() {
            std::fs::write(path, tags::tests::tone(0.3, 300. + 100. * (i % 3) as f32)).unwrap();
        }
        std::fs::write(&there[4], b"not music").unwrap();
        let shelf = Shelf::default();
        assert_eq!(shelf.find(&there, drop), Some(3));
        assert_eq!(shelf.find(&there, drop), None, "nothing changed");
        assert!(shelf.songs().iter().all(|s| s.found && s.path.starts_with(&dir)), "found files are played where they are");
        shelf.remove(&[shelf.songs()[0].uri.clone()]);
        assert!(there[0].is_file(), "the person's file is never deleted");
        assert_eq!(shelf.find(&there, drop), None, "a removed song stays away, also its double");
        std::fs::remove_file(&there[1]).unwrap();
        assert_eq!(shelf.find(&there, drop), Some(0));
        assert_eq!(shelf.songs().iter().map(|s| s.path.clone()).collect::<Vec<_>>(), [there[2].clone()]);
        shelf.show_hidden();
        assert_eq!(shelf.find(&there, drop), Some(1), "turning it on again brings removed songs back");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
