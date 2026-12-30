use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::effects::dsp::BANDS;
use crate::look::{Look, Mini, Popup, Shuffle, keep_known, or_usual};

const MAX_RECENT: usize = 10;
/// How many blocks the home page of the Tiles layout has.
pub const TILES: usize = 8;

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Prefs {
    pub recent_searches: Vec<String>,
    pub pins: Vec<String>,
    pub lib_grid: bool,
    pub start_with_windows: bool,
    pub auto_update: bool,
    pub close_to_tray: bool,
    pub notify_track_change: bool,
    pub autoplay_off: bool,
    /// The person's own files fade into each other for so many seconds.
    pub fade_seconds: u8,
    pub radio_asked: bool,
    pub hide_shortcuts: bool,
    pub zoom_pct: u16,
    pub cache_mb: u32,
    /// The sleep timer's own time, 0 until one was picked.
    pub sleep_minutes: u16,
    pub full_screen: bool,
    pub keep_lit: bool,
    pub save_battery: bool,
    /// A computer moves less while it runs on its battery, unless this is on.
    pub full_power: bool,
    pub find_music: bool,
    pub client_id: Option<String>,
    /// The Client ID came with a friend's invite code.
    pub with_code: bool,
    pub without_spotify: bool,
    #[serde(deserialize_with = "same_bands")]
    pub eq: [f32; BANDS.len()],
    pub eq_off: bool,
    pub eq_saved: Vec<(String, [f32; BANDS.len()])>,
    pub keybinds: BTreeMap<String, String>,
    pub keybinds_off: bool,
    pub overlay: bool,
    pub overlay_at: Option<(f32, f32)>,
    pub lyrics_size: u8,
    pub window_at: Option<Placed>,
    /// None until it was picked once.
    #[serde(deserialize_with = "or_usual")]
    pub shuffle: Option<Shuffle>,
    #[serde(deserialize_with = "or_usual")]
    pub shuffle_last: Shuffle,
    /// Drift: 0 plays songs the person knows, 100 plays new ones.
    pub drift_new: Option<u8>,
    /// Shows Spotify's own DJ under Liked Songs.
    pub dj_x: bool,
    /// Which block of the Tiles layout is in which place.
    pub tiles: Vec<u8>,
    /// The list of the next songs is put away in a layout that keeps it open.
    pub next_away: bool,
    /// When feedback was sent last, and what was written but not sent yet.
    pub feedback_at: f64,
    pub feedback_draft: String,
    #[serde(deserialize_with = "or_usual")]
    pub look: Look,
    #[serde(deserialize_with = "or_usual")]
    pub popup: Popup,
    #[serde(deserialize_with = "or_usual")]
    pub mini: Mini,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub full: bool,
}

fn same_bands<'de, D: serde::Deserializer<'de>>(from: D) -> Result<[f32; BANDS.len()], D::Error> {
    Ok(Vec::deserialize(from)?.try_into().unwrap_or_default())
}

pub const ZOOMS: [u16; 3] = [90, 100, 115];
pub const FADES: [u8; 4] = [0, 3, 6, 10];
pub const CACHES: [u32; 3] = [1024, 2048, 5120];

fn path() -> Option<PathBuf> {
    if cfg!(any(test, feature = "testing")) {
        return None;
    }
    crate::system::app_dir().map(|d| d.join(crate::system::PREFS_FILE))
}

/// The settings as they were when the app opened last, and as version 2 left them.
const COPY: &str = "copy";
const BEFORE: &str = "before-3";

fn whole(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok().filter(serde_json::Value::is_object)
}

/// A broken file is replaced by the copy. Without a file the person is new, or wanted to begin again.
fn read(path: &Path) -> Option<serde_json::Value> {
    whole(path).or_else(|| path.exists().then(|| whole(&path.with_extension(COPY))).flatten())
}

fn keep_copy(path: &Path) {
    if whole(path).is_some() {
        let _ = std::fs::copy(path, path.with_extension(COPY));
    }
}

fn drop_copies(path: &Path) {
    for copy in [COPY, BEFORE] {
        let _ = std::fs::remove_file(path.with_extension(copy));
    }
}

/// Changes the settings of an older version so that the person finds the app as they left it. False when there is nothing to change.
fn renew(saved: &mut serde_json::Value) -> bool {
    use crate::look::{Backdrop, Layout, MiniStyle};
    use serde_json::json;
    let Some(all) = saved.as_object_mut() else { return false };
    let had_mini = all.get("overlay").is_some_and(|on| on == true) || all.get("overlay_at").is_some_and(|at| !at.is_null());
    let look = all.entry("look").or_insert_with(|| serde_json::json!({}));
    let Some(look) = look.as_object_mut() else { return false };
    if look.contains_key("layout") {
        return false;
    }
    // Until version 3 there was only this layout.
    look.insert("layout".into(), json!(Layout::Glass));
    // The colours of the cover became a switch that works with every theme.
    if look.get("theme").is_some_and(|t| t == "Song") {
        look.insert("theme".into(), json!(crate::look::Theme::Night));
        look.insert("cover_tint".into(), json!(true));
    }
    // Spotify doesn't allow its covers to be blurred.
    if look.get("backdrop").is_some_and(|b| b == "Cover") {
        look.insert("backdrop".into(), json!(Backdrop::Gradient));
    }
    let mini = all.entry("mini").or_insert_with(|| json!({ "volume": true, "like": false }));
    if let Some(mini) = mini.as_object_mut() {
        // Nor buttons on top of them.
        let style = if mini.get("style").is_some_and(|s| s == "Cover") { MiniStyle::Dot } else { MiniStyle::Card };
        if mini.get("style").is_none_or(|s| s != "Slim") {
            mini.insert("style".into(), json!(style));
        }
        // It never made room for a game, so whoever used it still finds it there.
        if had_mini {
            mini.insert("over_games".into(), json!(true));
        }
    }
    true
}

impl Prefs {
    pub fn load() -> Self {
        let Some(path) = path() else { return Self::default() };
        let Some(mut saved) = read(&path) else { return Self::default() };
        let old = renew(&mut saved);
        let prefs = keep_known::<Self>(saved);
        if old {
            let _ = std::fs::copy(&path, path.with_extension(BEFORE));
            prefs.save();
        }
        prefs
    }

    /// For the start of the app: also keeps a copy, in case the file breaks later.
    pub fn open() -> Self {
        let prefs = Self::load();
        if let Some(path) = path() {
            keep_copy(&path);
        }
        prefs
    }

    /// Nothing of the person stays, not in the copies either.
    pub fn forget() {
        Self::default().save();
        if let Some(path) = path() {
            drop_copies(&path);
        }
    }

    /// The block in each place. Something odd in the file puts them back in order.
    pub fn tiles(&self) -> [u8; TILES] {
        let usual = std::array::from_fn(|i| i as u8);
        let mut sorted = self.tiles.clone();
        sorted.sort_unstable();
        if sorted == usual { self.tiles.clone().try_into().unwrap_or(usual) } else { usual }
    }

    pub fn swap_tiles(&mut self, a: usize, b: usize) {
        let mut tiles = self.tiles();
        if a < TILES && b < TILES {
            tiles.swap(a, b);
            self.tiles = tiles.to_vec();
            self.save();
        }
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let whole = p.with_extension("new");
            let _ = std::fs::write(&whole, bytes).and_then(|()| std::fs::rename(whole, p));
        }
    }

    pub fn remember_search(&mut self, q: &str) {
        let q = q.trim();
        if q.is_empty() {
            return;
        }
        self.recent_searches.retain(|s| !s.eq_ignore_ascii_case(q));
        self.recent_searches.insert(0, q.to_owned());
        self.recent_searches.truncate(MAX_RECENT);
    }

    pub fn forget_search(&mut self, q: &str) {
        self.recent_searches.retain(|s| s != q);
    }

    pub fn toggle_pin(&mut self, uri: &str) {
        if let Some(i) = self.pins.iter().position(|p| p == uri) {
            self.pins.remove(i);
        } else {
            self.pins.insert(0, uri.to_owned());
        }
    }

    /// The way to mix that the shuffle button turns on.
    pub fn last_shuffle(&self) -> Shuffle {
        if self.shuffle_last.mixes() { self.shuffle_last } else { Shuffle::Fresh }
    }

    pub fn pick_shuffle(&mut self, mode: Shuffle) {
        self.shuffle = Some(mode);
        self.choose_shuffle(mode);
        self.save();
    }

    /// Only changes what the shuffle button turns on, not what plays now.
    pub fn choose_shuffle(&mut self, mode: Shuffle) {
        if mode.mixes() {
            self.shuffle_last = mode;
        }
    }

    pub fn zoom(&self) -> u16 {
        if ZOOMS.contains(&self.zoom_pct) { self.zoom_pct } else { 100 }
    }

    pub fn cache(&self) -> u32 {
        if CACHES.contains(&self.cache_mb) { self.cache_mb } else { CACHES[0] }
    }

    pub fn pinned(&self, uri: &str) -> bool {
        self.pins.iter().any(|p| p == uri)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_searches_dedupe_case_insensitive_and_cap() {
        let mut p = Prefs::default();
        for i in 0..12 {
            p.remember_search(&format!("q{i}"));
        }
        p.remember_search(" Q5 ");
        p.remember_search("  ");
        assert_eq!(p.recent_searches.len(), MAX_RECENT);
        assert_eq!(p.recent_searches[0], "Q5");
        assert_eq!(p.recent_searches.iter().filter(|s| s.eq_ignore_ascii_case("q5")).count(), 1);
    }

    #[test]
    fn forget_search_removes_only_that_entry() {
        let mut p = Prefs::default();
        p.remember_search("a");
        p.remember_search("b");
        p.forget_search("a");
        assert_eq!(p.recent_searches, vec!["b".to_owned()]);
    }

    #[test]
    fn pins_toggle_and_old_files_still_load() {
        let mut p = Prefs::default();
        p.toggle_pin("a");
        p.toggle_pin("b");
        assert_eq!(p.pins, ["b", "a"]);
        p.toggle_pin("a");
        assert!(!p.pinned("a"));
        let old: Prefs = serde_json::from_str(r#"{"pins":["x"]}"#).unwrap();
        assert_eq!(old.pins, ["x"]);
        assert!(old.recent_searches.is_empty());
        let six_bands: Prefs = serde_json::from_str(r#"{"pins":["x"],"eq":[1,2,3,4,5,6]}"#).unwrap();
        assert_eq!((six_bands.pins.len(), six_bands.eq), (1, [0.; 10]));
        let kept = Prefs { eq: [1.5; 10], ..Default::default() };
        assert_eq!(serde_json::from_str::<Prefs>(&serde_json::to_string(&kept).unwrap()).unwrap(), kept);
    }

    #[test]
    fn a_new_version_keeps_every_setting_it_still_understands() {
        let mine = Prefs {
            client_id: Some("mine".into()),
            close_to_tray: true,
            auto_update: true,
            keybinds: [("play".to_owned(), "f9".to_owned())].into(),
            look: Look { text_pct: 110, dim: 20, ..Default::default() },
            ..Default::default()
        };
        let mut saved = serde_json::to_value(&mine).unwrap();
        assert_eq!(keep_known::<Prefs>(saved.clone()), mine);
        saved["from_another_version"] = true.into();
        saved["zoom_pct"] = "large".into();
        saved["pins"] = 7.into();
        saved["look"]["dim"] = "dark".into();
        let usual = Look::default().dim;
        assert_eq!(keep_known::<Prefs>(saved), Prefs { look: Look { dim: usual, ..mine.look.clone() }, ..mine });
    }

    #[test]
    fn people_who_update_keep_the_layout_they_know() {
        use crate::look::Layout;
        let layout = |saved: &str| {
            let mut saved = serde_json::from_str(saved).unwrap();
            let old = renew(&mut saved);
            (old, keep_known::<Prefs>(saved).look)
        };
        assert_eq!(layout(r#"{"pins":["x"]}"#).1.layout, Layout::Glass, "a file from before the looks");
        let (old, look) = layout(r#"{"look":{"theme":"Ember","dim":10}}"#);
        assert_eq!((old, look.layout, look.theme, look.dim), (true, Layout::Glass, crate::look::Theme::Ember, 10));
        assert_eq!(layout(r#"{"look":{"layout":"Tiles"}}"#).1.layout, Layout::Tiles);
        assert!(!layout(&serde_json::to_string(&Prefs::default()).unwrap()).0, "a new file is never changed again");
        assert_eq!(Prefs::default().look.layout, Layout::Calm, "new people start here");
    }

    #[test]
    fn looks_that_spotify_does_not_allow_become_the_closest_ones() {
        use crate::look::{Backdrop, MiniStyle, Theme};
        let now = |saved: &str| {
            let mut saved = serde_json::from_str(saved).unwrap();
            assert!(renew(&mut saved));
            keep_known::<Prefs>(saved)
        };
        let p = now(r#"{"look":{"theme":"Song","backdrop":"Cover","moving":true},"mini":{"style":"Cover","volume":false},"overlay_at":[40.0,60.0]}"#);
        assert_eq!((p.look.theme, p.look.cover_tint, p.look.backdrop, p.look.moving), (Theme::Night, true, Backdrop::Gradient, true));
        assert_eq!((p.mini.style, p.mini.volume, p.overlay_at), (MiniStyle::Dot, false, Some((40., 60.))), "it stays where it was dragged");
        assert_eq!(now(r#"{"mini":{"style":"Slim"}}"#).mini.style, MiniStyle::Slim);
        let old = now(r#"{"overlay":true}"#).mini;
        assert_eq!((old.style, old.volume, old.like), (MiniStyle::Card, true, false), "a file from before the shapes");
        assert!(p.mini.over_games && old.over_games, "it stays on top of games for those who used it");
        assert!(!now(r#"{"overlay":false,"overlay_at":null}"#).mini.over_games && !Prefs::default().mini.over_games);
    }

    #[test]
    fn a_broken_file_is_replaced_by_the_copy() {
        let dir = std::env::temp_dir().join(format!("rusty-player-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("prefs.json");
        let files = || std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(read(&path), None, "a new person");
        std::fs::write(&path, r#"{"pins":["x"]}"#).unwrap();
        keep_copy(&path);
        let mine = read(&path);
        assert!(mine.is_some());
        for broken in ["", "\0\0\0", r#"{"pins":["#, "7"] {
            std::fs::write(&path, broken).unwrap();
            keep_copy(&path);
            assert_eq!(read(&path), mine, "{broken:?} never gets into the copy");
        }
        std::fs::write(path.with_extension(BEFORE), "{}").unwrap();
        assert_eq!(files(), 3);
        drop_copies(&path);
        assert_eq!((files(), read(&path)), (1, None));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn blocks_swap_places_and_odd_orders_are_put_right() {
        let mut p = Prefs::default();
        assert_eq!(p.tiles(), [0, 1, 2, 3, 4, 5, 6, 7]);
        p.swap_tiles(0, 3);
        p.swap_tiles(1, 90);
        assert_eq!(p.tiles(), [3, 1, 2, 0, 4, 5, 6, 7]);
        for odd in [vec![1, 1, 2, 3, 4, 5, 6, 7], vec![0, 1], vec![9; 8]] {
            assert_eq!(Prefs { tiles: odd, ..Default::default() }.tiles(), [0, 1, 2, 3, 4, 5, 6, 7]);
        }
    }

    #[test]
    fn old_prefs_without_settings_fields_get_defaults() {
        let old: Prefs = serde_json::from_str(r#"{"recent_searches":["a"],"pins":[],"lib_grid":true}"#).unwrap();
        assert!(old.lib_grid && !old.start_with_windows && !old.close_to_tray);
        assert!(!old.notify_track_change);
        assert_eq!((old.zoom(), old.cache_mb), (100, 0));
        let with_dj: Prefs = serde_json::from_str(r#"{"dj":true,"dj_labels":"Both","dj_keys":{"play":"a"},"pins":["x"]}"#).unwrap();
        assert_eq!(with_dj, Prefs { pins: vec!["x".into()], ..Default::default() });
        let odd = Prefs { zoom_pct: 37, ..Default::default() };
        assert_eq!(odd.zoom(), 100);
        assert_eq!(Prefs { zoom_pct: 115, ..Default::default() }.zoom(), 115);
        assert_eq!(old.cache(), 1024);
        assert_eq!(Prefs { cache_mb: 777, ..Default::default() }.cache(), 1024);
        assert_eq!(Prefs { cache_mb: 5120, ..Default::default() }.cache(), 5120);
    }
}
