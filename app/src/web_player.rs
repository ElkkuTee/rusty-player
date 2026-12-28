//! Spotify's own web player on a hidden page. It plays the songs on Android, where Soloist doesn't exist.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::android::{Showing, run_in_web_player, show_playback, start_web_player, stop_web_player, web_player_token};
use crate::backend::Msg;
use crate::player::{Command, Status};
use crate::web_api::WebApi;
use crate::web_api::library::DEVICE_NAME;
use crate::web_api::player::{Remote, at_the_start, ends, from_web_player};

const UNREACHED: &str = "The player can't reach Spotify. Check your internet";
const TOO_OLD: &str = "Update Android System WebView in the Play Store and try again";
const NO_PREMIUM: &str = "Spotify only allows it with Premium";
const SIGN_IN_AGAIN: &str = "Sign out in Settings > Connection and sign in again";

/// What Spotify calls this player, while it is connected.
static DEVICE: Mutex<Option<String>> = Mutex::new(None);
/// What plays, and when the page said so.
static NOW: Mutex<Option<(Remote, Instant)>> = Mutex::new(None);
/// When the person last asked for the next song.
static SKIPPED: Mutex<Option<Instant>> = Mutex::new(None);
static TROUBLE: Mutex<&str> = Mutex::new(UNREACHED);
/// The cover on the lock screen: its address and its file.
static COVER: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);
/// Whether the lock screen shows a song from here, and not one of the person's own files.
static SHOWS: AtomicBool = AtomicBool::new(false);
static HEARD: OnceLock<async_channel::Sender<(String, String)>> = OnceLock::new();

pub fn device() -> Option<String> {
    DEVICE.lock().unwrap().clone()
}

/// Why nothing plays, as far as the player knows.
pub fn trouble() -> &'static str {
    *TROUBLE.lock().unwrap()
}

/// What plays right now, or none when another device plays.
pub fn now() -> Option<Remote> {
    let (mut remote, said) = NOW.lock().unwrap().clone()?;
    if remote.status == Status::Playing {
        remote.position.position_ms += said.elapsed().as_secs_f64() * 1000.;
    }
    Some(remote)
}

pub fn start() {
    start_web_player(DEVICE_NAME);
}

pub fn stop() {
    stop_web_player();
    *DEVICE.lock().unwrap() = None;
    *NOW.lock().unwrap() = None;
    show();
}

pub fn heard(what: String, more: String) {
    if let Some(tell) = HEARD.get() {
        let _ = tell.try_send((what, more));
    }
}

/// Answers the page. It has to run before the page opens.
pub fn listen(api: WebApi, http: reqwest::Client, out: async_channel::Sender<Msg>) {
    let (tell, hear) = async_channel::unbounded();
    let _ = HEARD.set(tell);
    tokio::spawn(async move {
        let (mut renew, mut refused) = (false, false);
        while let Ok((what, more)) = hear.recv().await {
            match what.as_str() {
                "token" => match api.token(std::mem::take(&mut renew)).await {
                    Ok(token) => web_player_token(&token),
                    Err(e) => {
                        log::warn!("web player gets no token: {e}");
                        // The page would wait for it forever.
                        stop();
                    }
                },
                "ready" => {
                    log::info!("web player ready");
                    refused = false;
                    *TROUBLE.lock().unwrap() = UNREACHED;
                    *DEVICE.lock().unwrap() = Some(more);
                }
                "state" => state(&more, &api, &http, &out).await,
                "gone" => {
                    stop();
                    start();
                }
                _ => {
                    log::warn!("web player {what}: {more}");
                    match what.as_str() {
                        "not_ready" => *DEVICE.lock().unwrap() = None,
                        "initialization_error" => *TROUBLE.lock().unwrap() = TOO_OLD,
                        "account_error" => *TROUBLE.lock().unwrap() = NO_PREMIUM,
                        "authentication_error" if !refused => {
                            (refused, renew) = (true, true);
                            start();
                        }
                        "authentication_error" => *TROUBLE.lock().unwrap() = SIGN_IN_AGAIN,
                        _ => {}
                    }
                }
            }
        }
    });
}

async fn state(said: &str, api: &WebApi, http: &reqwest::Client, out: &async_channel::Sender<Msg>) {
    let Some((remote, last)) = from_web_player(said) else {
        // Another device took over, or nothing plays anymore.
        *NOW.lock().unwrap() = None;
        show();
        let (api, out) = (api.clone(), out.clone());
        tokio::spawn(async move {
            if let Ok(r) = api.remote_state().await {
                let _ = out.send(Msg::Remote(r)).await;
            }
        });
        return;
    };
    let song = remote.item.clone().unwrap_or_default();
    let was = now();
    *NOW.lock().unwrap() = Some((remote.clone(), Instant::now()));
    log::debug!("web player state: {:?} at {} last {last}", remote.status, remote.position.position_ms);
    let skipped = SKIPPED.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(3));
    let over = last && at_the_start(&remote, &song.uri) && was.is_some_and(|r| ends(&r, &song.uri, skipped));
    show();
    if let Some(url) = remote.item.as_ref().and_then(|i| i.cover("large")) {
        fetch_cover(url.to_owned(), http.clone());
    }
    let _ = out.send(Msg::Remote(Some(remote))).await;
    if over {
        let out = out.clone();
        tokio::spawn(async move {
            // A song that still loads looks the same for a moment.
            tokio::time::sleep(Duration::from_millis(700)).await;
            if now().is_some_and(|r| at_the_start(&r, &song.uri)) {
                let _ = out.send(Msg::ListEnded(song)).await;
            }
        });
    }
}

/// Android wants the cover as a file.
fn fetch_cover(url: String, http: reqwest::Client) {
    static ASKED: Mutex<String> = Mutex::new(String::new());
    if std::mem::replace(&mut *ASKED.lock().unwrap(), url.clone()) == url {
        return;
    }
    let Some(dir) = crate::cache::dir().map(|d| d.join("lock-screen")) else { return };
    tokio::spawn(async move {
        let save = async {
            let bytes = http.get(&url).send().await?.error_for_status()?.bytes().await?;
            let name: String = url.rsplit('/').next().unwrap_or_default().chars().filter(char::is_ascii_alphanumeric).collect();
            let file = dir.join(name);
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(&file, bytes)?;
            anyhow::Ok(file)
        };
        match save.await {
            Ok(file) => {
                *COVER.lock().unwrap() = Some((url, file));
                show();
            }
            Err(e) => {
                log::warn!("cover for the lock screen: {e}");
                ASKED.lock().unwrap().clear();
            }
        }
    });
}

fn show() {
    let Some((remote, item)) = now().and_then(|r| r.item.clone().map(|i| (r, i))) else {
        if SHOWS.swap(false, Ordering::Relaxed) {
            show_playback(None);
        }
        return;
    };
    let playing = remote.status == Status::Playing;
    // A paused song doesn't push a file off the lock screen.
    if !playing && !SHOWS.load(Ordering::Relaxed) {
        return;
    }
    SHOWS.store(true, Ordering::Relaxed);
    let cover = COVER.lock().unwrap().clone().filter(|(url, _)| item.cover("large") == Some(url)).map(|(_, file)| file);
    show_playback(Some(Showing {
        title: item.name(),
        artist: &item.artists(),
        cover,
        long_ms: item.duration_ms() as u64,
        at_ms: remote.position.position_ms as u64,
        playing,
        web: true,
    }));
}

/// One of the person's own files takes over the lock screen, or leaves it.
pub fn show_file(song: Option<Showing>) {
    if song.is_some() {
        SHOWS.store(false, Ordering::Relaxed);
    } else if SHOWS.load(Ordering::Relaxed) {
        return;
    }
    show_playback(song);
}

/// Does it right on this phone, without asking Spotify's servers. False when that isn't possible.
pub fn does(command: &Command) -> bool {
    if device().is_none() || NOW.lock().unwrap().is_none() {
        return false;
    }
    run_in_web_player(&match command {
        Command::Play { uri: None } => "player.resume()".into(),
        Command::Pause => "player.pause()".into(),
        Command::SkipNext => {
            *SKIPPED.lock().unwrap() = Some(Instant::now());
            "player.nextTrack()".into()
        }
        Command::SkipPrev => "player.previousTrack()".into(),
        Command::Seek { position_ms } => format!("player.seek({position_ms})"),
        _ => return false,
    });
    true
}

/// A button on the lock screen or on headphones. False when it isn't for this player.
pub fn pressed(command: &Command) -> bool {
    SHOWS.load(Ordering::Relaxed) && {
        does(command);
        true
    }
}
