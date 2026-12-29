//! What only Android itself can do. The phone app fills this in, so the engine needs neither Java nor a window.

use std::path::PathBuf;
use std::sync::OnceLock;

use anyhow::{Context as _, Result};

use crate::player::Command;

/// The song that is playing, for the lock screen and the notification.
pub struct Showing<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub cover: Option<PathBuf>,
    pub long_ms: u64,
    pub at_ms: u64,
    pub playing: bool,
    /// Whether the hidden web player plays it.
    pub web: bool,
}

pub trait Phone: Send + Sync {
    fn files_dir(&self) -> Option<PathBuf>;
    fn open_browser(&self, url: &str) -> Result<()>;
    /// Until `may_sleep`, Android leaves the app awake and online behind the browser.
    fn stay_awake(&self);
    fn may_sleep(&self);
    /// The music on this phone, or nothing when the app may not look.
    fn music(&self) -> Option<Vec<PathBuf>>;
    fn show_playback(&self, song: Option<Showing>);
    fn start_web_player(&self, name: &str);
    fn stop_web_player(&self);
    fn web_player_token(&self, token: &str);
    fn run_in_web_player(&self, script: &str);
}

static PHONE: OnceLock<Box<dyn Phone>> = OnceLock::new();
type Pressed = Box<dyn Fn(Command) + Send + Sync>;
static PRESSED: OnceLock<Pressed> = OnceLock::new();

/// Has to come before everything else.
pub fn set(phone: impl Phone + 'static) {
    let _ = PHONE.set(Box::new(phone));
}

fn phone() -> &'static dyn Phone {
    PHONE.get().expect("the phone app calls phone::set first").as_ref()
}

pub fn files_dir() -> Option<PathBuf> {
    phone().files_dir()
}

pub fn open_browser(url: &str) -> Result<()> {
    phone().open_browser(url)
}

/// While one of these exists, Android leaves the app awake and online behind the browser.
pub struct Awake(());

pub fn stay_awake() -> Awake {
    phone().stay_awake();
    Awake(())
}

impl Drop for Awake {
    fn drop(&mut self) {
        phone().may_sleep();
    }
}

/// An address that opens this app from the browser. Android names a process after its app.
pub fn own_address() -> Option<String> {
    let name = std::fs::read_to_string("/proc/self/cmdline").ok()?;
    Some(format!("{}://open", name.split('\0').next()?))
}

pub fn music_on_phone() -> Option<Vec<PathBuf>> {
    phone().music()
}

pub fn show_playback(song: Option<Showing>) {
    phone().show_playback(song);
}

pub fn start_web_player(name: &str) {
    phone().start_web_player(name);
}

pub fn stop_web_player() {
    phone().stop_web_player();
}

pub fn web_player_token(token: &str) {
    phone().web_player_token(token);
}

pub fn run_in_web_player(script: &str) {
    phone().run_in_web_player(script);
}

/// `on` hears the buttons on the lock screen, in the notification and on headphones.
pub fn on_pressed(on: impl Fn(Command) + Send + Sync + 'static) {
    let _ = PRESSED.set(Box::new(on));
}

/// Someone pressed one of those buttons.
pub fn pressed(command: Command) {
    if crate::web_player::pressed(&command) {
        return;
    }
    if let Some(on) = PRESSED.get() {
        on(command);
    }
}

/// Where a new version waits until Android installs it.
pub fn update_file() -> Result<PathBuf> {
    let dir = files_dir().context("no place for the update")?.join("update");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("Rusty-Player.apk"))
}
