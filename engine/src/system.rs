#[cfg_attr(target_os = "macos", path = "system/macos.rs")]
#[cfg_attr(target_os = "windows", path = "system/windows.rs")]
#[cfg_attr(target_os = "android", path = "system/android.rs")]
mod os;

pub use os::{listening_ports, on_battery, screen_is_taken, set};

use std::path::{Path, PathBuf};

const APP_DIR: &str = "Rusty Player";
const OLD_APP_DIR: &str = "Rusty Spotify";
pub const PREFS_FILE: &str = "prefs.json";

pub fn test_root() -> Option<PathBuf> {
    std::env::var_os("RUSTY_PLAYER_DATA_ROOT").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Whether logins are kept apart from the person's own ones. A test in its own folder can still ask for the real login.
pub fn own_logins() -> bool {
    cfg!(any(test, feature = "testing")) || test_root().is_some() && std::env::var_os("RUSTY_PLAYER_REAL_LOGIN").is_none()
}

pub fn data_root() -> Option<PathBuf> {
    test_root().or_else(|| if cfg!(any(test, feature = "testing")) { Some(std::env::temp_dir().join("rusty-player-tests")) } else { os::data_root() })
}

/// Where the player keeps its own login.
pub fn login_root() -> Option<PathBuf> {
    if own_logins() { data_root() } else { os::data_root() }
}

fn app_dir_in(root: &Path) -> PathBuf {
    let (old, new) = (root.join(OLD_APP_DIR), root.join(APP_DIR));
    if !new.exists() && old.join(PREFS_FILE).is_file() { old } else { new }
}

pub fn app_dir() -> Option<PathBuf> {
    data_root().map(|root| app_dir_in(&root))
}

/// What the app keeps on the phone, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Storage {
    /// Copies of the songs that were added.
    pub songs: u64,
    /// Covers and pages, which come back by themselves.
    pub saved: u64,
}

fn bytes_in(dir: &Path) -> u64 {
    let inside = std::fs::read_dir(dir).into_iter().flatten().flatten();
    inside.filter_map(|e| Some((e.metadata().ok()?, e.path()))).map(|(m, path)| if m.is_dir() { bytes_in(&path) } else { m.len() }).sum()
}

fn saved_dirs() -> [Option<PathBuf>; 2] {
    [crate::files::covers_dir(), crate::cache::dir()]
}

pub fn storage() -> Storage {
    let all = |dirs: &[Option<PathBuf>]| dirs.iter().flatten().map(|d| bytes_in(d)).sum();
    Storage { songs: all(&[crate::files::music_dir()]), saved: all(&saved_dirs()) }
}

pub fn clear_saved() {
    for dir in saved_dirs().iter().flatten() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn move_old_data(root: &Path) -> bool {
    let from = app_dir_in(root);
    from.ends_with(OLD_APP_DIR) && std::fs::rename(from, root.join(APP_DIR)).is_ok()
}

pub fn adopt_old_data() {
    if data_root().is_some_and(|root| move_old_data(&root)) && test_root().is_none() {
        #[cfg(target_os = "windows")]
        os::adopt_old_start();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_never_touch_the_real_data() {
        assert_ne!(data_root(), os::data_root());
        let mut prefs = crate::store::Prefs::load();
        assert_eq!(prefs, Default::default());
        prefs.client_id = Some("test".into());
        prefs.save();
        assert_eq!(crate::store::Prefs::load(), Default::default());
    }

    #[test]
    fn settings_come_along_from_the_old_name() {
        let root = std::env::temp_dir().join(format!("rusty-player-test-move-{}", std::process::id()));
        let (old, new) = (root.join(OLD_APP_DIR), root.join(APP_DIR));
        assert!(!move_old_data(&root) && app_dir_in(&root) == new);
        std::fs::create_dir_all(old.join("cache")).unwrap();
        std::fs::write(old.join(PREFS_FILE), "mine").unwrap();
        #[cfg(target_os = "windows")]
        {
            let in_use = std::fs::File::open(old.join(PREFS_FILE)).unwrap();
            assert!(!move_old_data(&root), "the old version still runs");
            assert_eq!(app_dir_in(&root), old, "its settings are used until then");
            drop(in_use);
        }
        assert!(move_old_data(&root));
        assert_eq!(app_dir_in(&root), new);
        assert!(new.join("cache").is_dir() && !old.exists());
        assert_eq!(std::fs::read_to_string(new.join(PREFS_FILE)).unwrap(), "mine");
        assert!(!move_old_data(&root));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finds_the_ports_a_process_listens_on() {
        let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        assert!(super::listening_ports(std::process::id()).contains(&port));
        drop(held);
        assert!(!super::listening_ports(std::process::id()).contains(&port));
    }
}
