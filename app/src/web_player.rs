//! Spotify's own web player on a hidden page. It plays the songs on Android, where Soloist doesn't exist.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::android::{Showing, run_in_web_player, show_playback, start_web_player, stop_web_player, web_player_token};
use crate::backend::{Msg, OnPhone};
use crate::player::{Command, QueueEntry, Status};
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
/// What Spotify plays next, and what the player said when that was asked.
static NEXT: Mutex<(String, Vec<QueueEntry>)> = Mutex::new((String::new(), Vec::new()));
/// When the person last asked for the next song.
static SKIPPED: Mutex<Option<Instant>> = Mutex::new(None);
static TROUBLE: Mutex<&str> = Mutex::new(UNREACHED);
/// The cover on the lock screen: its address and its file.
static COVER: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);
/// Whether the lock screen shows a song from here, and not one of the person's own files.
static SHOWS: AtomicBool = AtomicBool::new(false);
static HEARD: OnceLock<async_channel::Sender<(String, String)>> = OnceLock::new();
static TOLD: OnceLock<async_channel::Sender<Msg>> = OnceLock::new();
/// How it goes, and how often that has changed.
static GOES: Mutex<(OnPhone, u64)> = Mutex::new((OnPhone::Off, 0));

/// The page can load and then never say a word.
const PATIENCE: Duration = Duration::from_secs(30);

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

/// Counts up with each change.
fn goes(now: OnPhone) -> u64 {
    let mut state = GOES.lock().unwrap();
    if state.0 != now {
        *state = (now, state.1 + 1);
        if let Some(tell) = TOLD.get() {
            let _ = tell.try_send(Msg::OnPhone(now));
        }
    }
    state.1
}

fn fails(why: &'static str) {
    *TROUBLE.lock().unwrap() = why;
    goes(OnPhone::Failed(why));
}

pub fn start() {
    if device().is_none() {
        let turn = goes(OnPhone::Starting);
        tokio::spawn(async move {
            tokio::time::sleep(PATIENCE).await;
            if *GOES.lock().unwrap() == (OnPhone::Starting, turn) {
                fails(UNREACHED);
            }
        });
    }
    start_web_player(DEVICE_NAME);
}

pub fn stop() {
    stop_web_player();
    *DEVICE.lock().unwrap() = None;
    *NOW.lock().unwrap() = None;
    goes(OnPhone::Off);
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
    let _ = TOLD.set(out.clone());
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
                        fails(UNREACHED);
                    }
                },
                "ready" => {
                    log::info!("web player ready");
                    refused = false;
                    *TROUBLE.lock().unwrap() = UNREACHED;
                    *DEVICE.lock().unwrap() = Some(more);
                    goes(OnPhone::Ready);
                }
                "state" => state(&more, &api, &http, &out).await,
                "gone" => {
                    stop();
                    start();
                }
                _ => {
                    log::warn!("web player {what}: {more}");
                    match what.as_str() {
                        "not_ready" => {
                            *DEVICE.lock().unwrap() = None;
                            goes(OnPhone::Starting);
                        }
                        "initialization_error" => fails(TOO_OLD),
                        "account_error" => fails(NO_PREMIUM),
                        "authentication_error" if !refused => {
                            (refused, renew) = (true, true);
                            start();
                        }
                        "authentication_error" => fails(SIGN_IN_AGAIN),
                        "offline" | "refused" => fails(UNREACHED),
                        _ => {}
                    }
                }
            }
        }
    });
}

async fn state(said: &str, api: &WebApi, http: &reqwest::Client, out: &async_channel::Sender<Msg>) {
    let Some((mut remote, last)) = from_web_player(said) else {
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
    remote.upcoming = up_next(&remote, api, out);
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

/// The page only knows the next song or two. Spotify's servers know more, but hear of a change a moment later.
fn up_next(remote: &Remote, api: &WebApi, out: &async_channel::Sender<Msg>) -> Vec<QueueEntry> {
    let near = remote.upcoming.clone();
    let uris: Vec<&str> = remote.item.iter().chain(near.iter().map(|q| &q.item)).map(|i| i.uri.as_str()).collect();
    let asked = format!("{uris:?} {:?}", remote.options);
    let mut next = NEXT.lock().unwrap();
    if next.0 == asked {
        return if next.1.is_empty() { near } else { next.1.clone() };
    }
    *next = (asked.clone(), Vec::new());
    let Some(first) = near.first().map(|q| q.item.name().to_owned()) else { return near };
    let (api, out) = (api.clone(), out.clone());
    tokio::spawn(async move {
        for pause in [700, 1500, 3000] {
            tokio::time::sleep(Duration::from_millis(pause)).await;
            if NEXT.lock().unwrap().0 != asked {
                return;
            }
            let all = match api.up_next().await {
                Ok(all) => all,
                Err(e) => {
                    log::warn!("next songs: {e}");
                    continue;
                }
            };
            if all.first().is_none_or(|q| q.item.name() != first) {
                continue;
            }
            {
                let mut next = NEXT.lock().unwrap();
                if next.0 != asked {
                    return;
                }
                next.1 = all.clone();
            }
            if let Some((remote, _)) = &mut *NOW.lock().unwrap() {
                remote.upcoming = all;
            }
            if let Some(remote) = now() {
                let _ = out.send(Msg::Remote(Some(remote))).await;
            }
            return;
        }
    });
    near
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
            "skip('nextTrack')".into()
        }
        Command::SkipPrev => "skip('previousTrack')".into(),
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
