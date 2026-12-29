use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::nav::Route;

pub const ME_AGE: Duration = Duration::from_secs(24 * 3600);
pub const LIBRARY_AGE: Duration = Duration::from_secs(30 * 60);
pub const HOME_AGE: Duration = Duration::from_secs(10 * 60);
pub const PAGE_AGE: Duration = Duration::from_secs(3600);
pub const PROFILE_AGE: Duration = Duration::from_secs(24 * 3600);
/// Drift asks for the songs of a genre once a day.
pub const DRIFT_AGE: Duration = Duration::from_secs(24 * 3600);
pub const SONG_AGE: Duration = Duration::from_secs(90 * 24 * 3600);
pub const ME: &str = "me";
pub const LIBRARY: &str = "library";
pub const HOME: &str = "home";
pub const PROFILE: &str = "profile";

#[derive(Serialize, Deserialize)]
struct Entry<T> {
    saved_at: u64,
    data: T,
}

pub struct Cached<T> {
    pub data: T,
    pub fresh: bool,
}

pub fn dir() -> Option<PathBuf> {
    crate::system::app_dir().map(|d| d.join("cache"))
}

fn file(key: &str) -> Option<PathBuf> {
    let name: String = key.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    dir().map(|d| d.join(format!("{name}.json")))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn fresh(saved_at: u64, now: u64, max_age: Duration) -> bool {
    now.saturating_sub(saved_at) < max_age.as_secs()
}

pub fn page_key(route: &Route) -> Option<String> {
    let (kind, id) = match route {
        Route::Liked => ("liked", ""),
        Route::Playlist(id) => ("playlist", id.as_str()),
        Route::Album(id) => ("album", id.as_str()),
        Route::Artist(id) => ("artist", id.as_str()),
        Route::Show(id) => ("show", id.as_str()),
        Route::Home | Route::Files(_) | Route::Library | Route::Drift | Route::NextUp | Route::Search(_) | Route::Settings | Route::Profile | Route::Lyrics => return None,
    };
    Some(format!("page-{kind}-{id}"))
}

pub fn members_key(playlist_id: &str) -> String {
    format!("members-{playlist_id}")
}

pub fn lyrics_key(uri: &str) -> String {
    format!("lyrics-{uri}")
}

pub fn load<T: DeserializeOwned>(key: &str, max_age: Duration) -> Option<Cached<T>> {
    let bytes = std::fs::read(file(key)?).ok()?;
    let entry: Entry<T> = serde_json::from_slice(&bytes).ok()?;
    Some(Cached { fresh: fresh(entry.saved_at, now(), max_age), data: entry.data })
}

pub fn save<T: Serialize>(key: &str, data: &T) {
    let Some(path) = file(key) else { return };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec(&Entry { saved_at: now(), data }) {
        let _ = std::fs::write(path, bytes);
    }
}

pub fn forget(key: &str) {
    if let Some(path) = file(key) {
        let _ = std::fs::remove_file(path);
    }
}

pub fn clear() {
    if let Some(d) = dir() {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_go_stale_after_their_age() {
        assert!(fresh(100, 150, Duration::from_secs(60)));
        assert!(!fresh(100, 160, Duration::from_secs(60)));
        assert!(fresh(200, 150, Duration::from_secs(60)));
    }

    #[test]
    fn page_keys_are_file_safe_and_distinct() {
        assert_eq!(page_key(&Route::Album("a1".into())).as_deref(), Some("page-album-a1"));
        assert_eq!(page_key(&Route::Liked).as_deref(), Some("page-liked-"));
        assert_eq!(page_key(&Route::Home), None);
        assert!(file("page-album-a1").is_some_and(|p| p.ends_with("page-album-a1.json")));
    }
}
