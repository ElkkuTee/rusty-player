use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::effects::dsp::BANDS;
use crate::look::{Look, Mini, Popup, keep_known, or_usual};

const MAX_RECENT: usize = 10;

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
    pub radio_asked: bool,
    pub hide_shortcuts: bool,
    pub zoom_pct: u16,
    pub cache_mb: u32,
    /// The sleep timer's own time, 0 until one was picked.
    pub sleep_minutes: u16,
    pub full_screen: bool,
    pub keep_lit: bool,
    pub save_battery: bool,
    pub mix_sound: bool,
    pub find_music: bool,
    pub client_id: Option<String>,
    pub without_spotify: bool,
    pub connect_left: bool,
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
pub const CACHES: [u32; 3] = [1024, 2048, 5120];

fn path() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::system::app_dir().map(|d| d.join(crate::system::PREFS_FILE))
}

impl Prefs {
    pub fn load() -> Self {
        path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).map(keep_known).unwrap_or_default()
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
