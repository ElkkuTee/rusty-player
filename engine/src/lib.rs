//! Everything in Rusty Player that never draws: Spotify, sign-in, the queue, the person's own files, the equalizer and the saved settings.

pub mod backend;
pub mod cache;
pub mod drift;
pub mod effects;
pub mod feedback;
pub mod files;
pub mod http;
#[expect(dead_code)]
pub mod jam;
pub mod keybinds;
pub mod look;
pub mod lyrics;
pub mod mix;
pub mod nav;
#[cfg(target_os = "android")]
pub mod phone;
pub mod picks;
pub mod player;
pub mod queue;
pub mod secrets;
pub mod setup;
pub mod start;
pub mod state;
pub mod store;
pub mod system;
pub mod tint;
pub mod update;
pub mod web_api;
#[cfg(target_os = "android")]
pub mod web_player;

/// Phones and tablets have one window, no tray and no global keybinds.
pub const MOBILE: bool = cfg!(target_os = "android");

/// Whether the screens are the ones for phones and tablets. A test build on a PC shows them too with `RUSTY_PLAYER_PHONE=411x891`.
pub fn mobile() -> bool {
    MOBILE || cfg!(debug_assertions) && pretend().is_some()
}

#[cfg(any(test, feature = "testing"))]
thread_local! {
    pub static PRETEND: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) };
}

#[cfg(any(test, feature = "testing"))]
pub fn pretend() -> Option<(f32, f32)> {
    PRETEND.get()
}

#[cfg(not(any(test, feature = "testing")))]
pub fn pretend() -> Option<(f32, f32)> {
    static ROOM: std::sync::OnceLock<Option<(f32, f32)>> = std::sync::OnceLock::new();
    *ROOM.get_or_init(|| {
        let room = std::env::var("RUSTY_PLAYER_PHONE").ok()?;
        let (wide, tall) = room.split_once('x')?;
        Some((wide.parse().ok()?, tall.parse().ok()?))
    })
}

pub fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as f64
}
