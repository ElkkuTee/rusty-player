use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use tokio::io::{AsyncBufReadExt as _, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command as Process};
use tokio::sync::oneshot;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message};

use super::{Command, Event, Health};

pub(crate) const DEVICE_NAME: &str = "Rusty Player";
pub(crate) const EXIT_EXPIRED: i32 = 10;
#[cfg(target_os = "windows")]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(target_os = "windows")]
pub(crate) const EXE_NAME: &str = "soloist.exe";
#[cfg(not(target_os = "windows"))]
pub(crate) const EXE_NAME: &str = "soloist";
const PAIRED_WAIT: Duration = Duration::from_secs(10);
/// A button pressed while the player signs in still counts for this long.
const EARLY_LASTS: Duration = Duration::from_secs(8);
const NO_KEY_MARKER: &str = "API key setup is incomplete";
const TROUBLE: [&str; 12] =
    ["error", "fail", "denied", "refused", "reject", "invalid", "expired", "unable", "cannot", "not allowed", "premium", "warn"];
const SAID_LEN: usize = 200;
static TROUBLE_SAID: Mutex<Option<String>> = Mutex::new(None);
/// The account the player says it uses. It only tells this in its output, not over the socket.
static ACCOUNT_SAID: Mutex<Option<String>> = Mutex::new(None);
const ACCOUNT_MARKER: &str = "logged in as ";

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub enum Control {
    Send(Command),
    Restart,
    SignIn,
    Hold(Hold),
    Shutdown,
}

pub struct Hold {
    stopped: oneshot::Sender<()>,
    work_ends: oneshot::Receiver<()>,
}

pub enum Update {
    Event(Event),
    Health(Health),
    PairingEnded(Option<String>),
    /// The player is signed in, but to another account than the library.
    OtherAccount(bool),
}

enum Ended {
    SocketClosed,
    Restart,
    Retry,
    Hold(Hold),
    Shutdown,
}

pub async fn while_stopped<T>(ctl: &async_channel::Sender<Control>, work: impl Future<Output = T>) -> T {
    let (stopped, is_stopped) = oneshot::channel();
    let (working, work_ends) = oneshot::channel::<()>();
    let _ = ctl.send(Control::Hold(Hold { stopped, work_ends })).await;
    let _ = is_stopped.await;
    let result = work.await;
    drop(working);
    result
}

pub(crate) fn data_dir() -> PathBuf {
    let soloist = crate::system::data_root().unwrap_or_default().join("soloist");
    if cfg!(target_os = "windows") { soloist.join("data") } else { soloist }
}

pub(crate) fn install_dir() -> Option<PathBuf> {
    crate::system::app_dir().map(|d| d.join("soloist"))
}

pub(crate) fn find_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let near_app = exe.ancestors().skip(1).map(|d| d.join("soloist"));
    install_dir().into_iter().chain(near_app).map(|d| d.join(EXE_NAME)).find(|p| p.is_file())
}

async fn read_port() -> Option<u16> {
    tokio::fs::read_to_string(data_dir().join("ws.port")).await.ok()?.trim().parse().ok()
}

async fn connect(port: u16) -> Option<Socket> {
    tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}")).await.ok().map(|(ws, _)| ws)
}

pub(crate) fn trouble(line: &str) -> Option<String> {
    let said = line.split_once("] ").map_or(line, |(_, said)| said).trim();
    let lower = said.to_lowercase();
    TROUBLE.iter().any(|w| lower.contains(w)).then(|| said.chars().filter(|c| !c.is_control()).take(SAID_LEN).collect())
}

fn account_in(line: &str) -> Option<&str> {
    line.split_once(ACCOUNT_MARKER)?.1.split_whitespace().next()
}

fn differs(said: Option<&str>, mine: Option<&str>) -> bool {
    matches!((said, mine), (Some(said), Some(mine)) if !said.eq_ignore_ascii_case(mine))
}

fn account_said() -> Option<String> {
    ACCOUNT_SAID.lock().expect("player account lock").clone()
}

/// The player keeps the account of the Spotify app that picked it as a device.
/// With another account than the library's, songs start wrong or not at all.
async fn on_other_account() -> bool {
    let Some(mine) = crate::jam::auth::saved().and_then(|c| c.username) else { return false };
    for _ in 0..10 {
        if let Some(said) = account_said() {
            return differs(Some(&said), Some(&mine));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

fn take_trouble() -> Option<String> {
    TROUBLE_SAID.lock().expect("player words lock").take()
}

fn watch_output(stream: impl tokio::io::AsyncRead + Unpin + Send + 'static, no_key: Arc<AtomicBool>) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stream).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.contains(NO_KEY_MARKER) {
                no_key.store(true, Ordering::Relaxed);
            }
            if let Some(account) = account_in(&line) {
                *ACCOUNT_SAID.lock().expect("player account lock") = Some(account.to_string());
            }
            if let Some(said) = trouble(&line) {
                *TROUBLE_SAID.lock().expect("player words lock") = Some(said);
            }
        }
    });
}

#[cfg(target_os = "macos")]
fn watchdog(owner: u32, child: u32) -> std::io::Result<std::process::Child> {
    const SCRIPT: &str = "while kill -0 $1 && kill -0 $2; do sleep 1; done; kill -0 $1 || kill $2";
    std::process::Command::new("/bin/sh")
        .args(["-c", SCRIPT, "sh", &owner.to_string(), &child.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

#[cfg(target_os = "macos")]
fn bind_to_app(child: &Child) {
    if let Some(Ok(mut watch)) = child.id().map(|pid| watchdog(std::process::id(), pid)) {
        std::thread::spawn(move || watch.wait());
    }
}

#[cfg(target_os = "android")]
fn bind_to_app(_: &Child) {}

#[cfg(target_os = "windows")]
fn bind_to_app(child: &Child) {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let job = *JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return 0;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size);
        job as usize
    });
    if job != 0
        && let Some(process) = child.raw_handle()
    {
        unsafe { AssignProcessToJobObject(job as HANDLE, process as HANDLE) };
    }
}

async fn spawn() -> Result<(Child, Socket), Health> {
    let exe = find_exe().ok_or(Health::NotInstalled)?;
    let _ = tokio::fs::remove_file(data_dir().join("ws.port")).await;
    *ACCOUNT_SAID.lock().expect("player account lock") = None;
    let cache = crate::store::Prefs::load().cache().to_string();
    let mut command = Process::new(&exe);
    #[cfg(target_os = "windows")]
    command.creation_flags(CREATE_NO_WINDOW);
    command.args(["-n", DEVICE_NAME, "-w", "127.0.0.1:0", "-z", &cache]).arg("-D").arg(data_dir());
    if let Some(root) = crate::system::test_root() {
        command.arg("-C").arg(root.join("soloist").join("cache"));
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| Health::Stopped(format!("Could not start Soloist: {e}")))?;
    bind_to_app(&child);
    let no_key = Arc::new(AtomicBool::new(false));
    if let Some(out) = child.stdout.take() {
        watch_output(out, no_key.clone());
    }
    if let Some(err) = child.stderr.take() {
        watch_output(err, no_key.clone());
    }
    for _ in 0..150 {
        if let Ok(Some(status)) = child.try_wait() {
            tokio::time::sleep(Duration::from_millis(100)).await;
            return Err(match status.code() {
                Some(EXIT_EXPIRED) => Health::Expired,
                _ if no_key.load(Ordering::Relaxed) => Health::NoKey,
                code => Health::Stopped(format!("Soloist exited ({})", code.map_or("no code".into(), |c| c.to_string()))),
            });
        }
        if let Some(port) = read_port().await
            && let Some(ws) = connect(port).await
        {
            return Ok((child, ws));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(Health::Stopped("Soloist did not open its control port".into()))
}

fn sign_player_in(http: &reqwest::Client, pid: Option<u32>, out: &async_channel::Sender<Update>) {
    let (http, out) = (http.clone(), out.clone());
    tokio::spawn(async move {
        take_trouble();
        let why = match (pid, crate::jam::auth::saved()) {
            (Some(pid), Some(account)) => match super::pair::pair(&http, pid, &account).await {
                Ok(()) => {
                    tokio::time::sleep(PAIRED_WAIT).await;
                    take_trouble()
                }
                Err(e) => Some(e.to_string()),
            },
            _ => Some("The second Spotify sign-in is missing. Log out, then sign in again.".into()),
        };
        let _ = out.send(Update::PairingEnded(why)).await;
    });
}

async fn session(
    ws: Socket,
    pid: Option<u32>,
    http: &reqwest::Client,
    ctl: &async_channel::Receiver<Control>,
    out: &async_channel::Sender<Update>,
) -> Ended {
    let mut logged_in = None;
    let mut early: Vec<(std::time::Instant, Command)> = Vec::new();
    let mut other = false;
    let mut look = tokio::time::interval(Duration::from_millis(500));
    let (mut tx, mut rx) = ws.split();
    if tx.send(Message::text(Command::GetQueue { limit: Some(10) }.to_json())).await.is_err() {
        return Ended::SocketClosed;
    }
    loop {
        if logged_in == Some(true) {
            for (_, cmd) in early.drain(..).filter(|(t, _)| t.elapsed() < EARLY_LASTS) {
                if tx.send(Message::text(cmd.to_json())).await.is_err() {
                    return Ended::SocketClosed;
                }
            }
        }
        tokio::select! {
            msg = rx.next() => match msg {
                Some(Ok(Message::Text(text))) => {
                    let Ok(mut ev) = serde_json::from_str::<Event>(&text) else { continue };
                    if let Event::AuthState { logged_in: now, .. } = &mut ev {
                        if !*now && logged_in.is_none() && !crate::web_api::offline() {
                            sign_player_in(http, pid, out);
                        }
                        other = *now && !crate::web_api::offline() && on_other_account().await;
                        *now &= !other;
                        let _ = out.send(Update::OtherAccount(other)).await;
                        logged_in = Some(*now);
                    } else if other {
                        continue;
                    }
                    let _ = out.send(Update::Event(ev)).await;
                }
                Some(Ok(_)) => {}
                _ => return Ended::SocketClosed,
            },
            _ = look.tick(), if other => {
                if !on_other_account().await {
                    (other, logged_in) = (false, Some(true));
                    let _ = out.send(Update::OtherAccount(false)).await;
                    let ev = Event::AuthState { logged_in: true, is_active: false, device_name: DEVICE_NAME.into() };
                    let _ = out.send(Update::Event(ev)).await;
                    if tx.send(Message::text(Command::GetState.to_json())).await.is_err() {
                        return Ended::SocketClosed;
                    }
                }
            }
            c = ctl.recv() => match c {
                Ok(Control::Send(cmd)) if logged_in != Some(true) => early.push((std::time::Instant::now(), cmd)),
                Ok(Control::Send(cmd)) => {
                    if tx.send(Message::text(cmd.to_json())).await.is_err() {
                        return Ended::SocketClosed;
                    }
                }
                Ok(Control::SignIn) => {
                    if logged_in == Some(false) {
                        sign_player_in(http, pid, out);
                    }
                }
                Ok(Control::Restart) => return Ended::Restart,
                Ok(Control::Hold(hold)) => return Ended::Hold(hold),
                Ok(Control::Shutdown) | Err(_) => return Ended::Shutdown,
            },
        }
    }
}

async fn idle(ctl: &async_channel::Receiver<Control>) -> Ended {
    loop {
        match ctl.recv().await {
            Ok(Control::Restart) => return Ended::Restart,
            Ok(Control::Hold(hold)) => return Ended::Hold(hold),
            Ok(Control::Send(_) | Control::SignIn) => {}
            Ok(Control::Shutdown) | Err(_) => return Ended::Shutdown,
        }
    }
}

async fn stop(child: &mut Option<Child>) {
    if let Some(mut c) = child.take() {
        let _ = c.kill().await;
    }
}

pub async fn run(http: reqwest::Client, ctl: async_channel::Receiver<Control>, out: async_channel::Sender<Update>) {
    crate::setup::remove_old_players();
    let mut child: Option<Child> = None;
    let mut backoff = Duration::from_secs(1);
    loop {
        let _ = out.send(Update::Health(Health::Starting)).await;
        let running = child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
        let existing = match read_port().await {
            Some(port) if running || child.is_none() => connect(port).await,
            _ => None,
        };
        let ready = match existing {
            Some(ws) => Ok(ws),
            None => {
                stop(&mut child).await;
                spawn().await.map(|(c, ws)| {
                    child = Some(c);
                    ws
                })
            }
        };
        let ended = match ready {
            Ok(ws) => {
                backoff = Duration::from_secs(1);
                let pid = child.as_ref().and_then(Child::id);
                crate::effects::player_started(pid);
                let _ = out.send(Update::Health(Health::Running)).await;
                session(ws, pid, &http, &ctl, &out).await
            }
            Err(health) => {
                let fatal = matches!(health, Health::NotInstalled | Health::Expired | Health::NoKey);
                let _ = out.send(Update::Health(health)).await;
                if fatal {
                    idle(&ctl).await
                } else {
                    let pause = backoff;
                    backoff = (backoff * 2).min(Duration::from_secs(10));
                    tokio::select! {
                        _ = tokio::time::sleep(pause) => Ended::Retry,
                        ended = idle(&ctl) => ended,
                    }
                }
            }
        };
        match ended {
            Ended::Retry => {}
            Ended::Hold(hold) => {
                stop(&mut child).await;
                let _ = hold.stopped.send(());
                let _ = hold.work_ends.await;
            }
            Ended::Shutdown => {
                stop(&mut child).await;
                return;
            }
            Ended::Restart => {
                stop(&mut child).await;
                crate::setup::remove_old_players();
            }
            Ended::SocketClosed => {
                let _ = out.send(Update::Health(Health::Stopped("Player stopped".into()))).await;
                tokio::time::sleep(backoff).await;
            }
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_player_ends_when_its_owner_dies() {
        let sleeper = || std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let (mut owner, mut player) = (sleeper(), sleeper());
        let mut watch = watchdog(owner.id(), player.id()).unwrap();
        owner.kill().unwrap();
        owner.wait().unwrap();
        assert!(!player.wait().unwrap().success());
        watch.wait().unwrap();
    }
}

#[cfg(test)]
mod trouble_tests {
    use super::*;

    #[test]
    fn the_player_stays_stopped_until_the_work_is_done() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (ctl, orders) = async_channel::unbounded();
            let stopped = std::cell::Cell::new(false);
            let player = async {
                let Ended::Hold(mut hold) = idle(&orders).await else { panic!("it was not asked to stop") };
                stopped.set(true);
                hold.stopped.send(()).unwrap();
                assert!(hold.work_ends.try_recv().is_err_and(|e| e == oneshot::error::TryRecvError::Empty), "the work still runs");
                let _ = hold.work_ends.await;
                stopped.set(false);
            };
            let work = while_stopped(&ctl, async {
                assert!(stopped.get(), "the player stops first");
                tokio::time::sleep(Duration::from_millis(20)).await;
                assert!(stopped.get(), "and waits");
                7
            });
            assert_eq!(tokio::join!(work, player).0, 7);
            assert!(!stopped.get());
            drop(orders);
            assert_eq!(while_stopped(&ctl, async { 8 }).await, 8, "it works without a player too");
        });
    }

    #[test]
    #[ignore = "runs Spotify's real player in RUSTY_PLAYER_DATA_ROOT"]
    fn the_real_player_takes_a_new_key_and_forgets_it() {
        assert!(crate::system::test_root().is_some() && crate::web_api::offline(), "never in the real data");
        let key = |c: &str| format!("spak_{}", c.repeat(32));
        let kept = || std::fs::read(data_dir().join("credentials").join("api_key")).ok();
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        runtime.block_on(async {
            let (ctl, orders) = async_channel::unbounded();
            let (out, news) = async_channel::unbounded();
            let player = tokio::spawn(run(crate::http::client(), orders, out));
            let until = async |wanted: Health| {
                let wait = async { while !matches!(news.recv().await.unwrap(), Update::Health(h) if h == wanted) {} };
                tokio::time::timeout(Duration::from_secs(25), wait).await.unwrap_or_else(|_| panic!("never {wanted:?}"));
            };
            until(Health::NoKey).await;
            while_stopped(&ctl, crate::setup::save_key(&key("a"))).await.unwrap();
            until(Health::Running).await;
            let first = kept().expect("no key was saved");
            assert!(crate::setup::save_key(&key("b")).await.is_err(), "a running player keeps its folder locked");
            while_stopped(&ctl, crate::setup::save_key(&key("b"))).await.unwrap();
            until(Health::Running).await;
            assert_ne!(kept().unwrap(), first, "the new key replaced the old one");
            while_stopped(&ctl, crate::setup::forget_everything()).await.unwrap();
            assert!(!data_dir().exists(), "nothing of the player is left");
            until(Health::NoKey).await;
            ctl.send(Control::Shutdown).await.unwrap();
            player.await.unwrap();
        });
    }

    #[test]
    fn only_trouble_is_kept_and_in_plain_words() {
        assert_eq!(trouble("18:32:23.119 I [/f:170                          ] zeroconf: received addUser"), None);
        assert_eq!(trouble("18:32:23.119 E [/f:12   ] Login failed: no access \n").as_deref(), Some("Login failed: no access"));
        assert_eq!(trouble("Key refused").as_deref(), Some("Key refused"));
        assert_eq!(trouble(&format!("error {}", "x".repeat(900))).map(|l| l.len()), Some(SAID_LEN));
    }
}

#[cfg(test)]
mod account_tests {
    use super::*;

    #[test]
    fn the_player_account_is_read_from_its_output() {
        assert_eq!(account_in("2026-12-27 15:13:01.259: logged in as Someone1\r"), Some("Someone1"));
        assert_eq!(account_in("2026-12-27 15:13:00.200: restoring session"), None);
    }

    #[test]
    fn only_a_known_different_account_counts() {
        assert!(differs(Some("someone"), Some("me")));
        assert!(!differs(Some("Me"), Some("me")));
        assert!(!differs(None, Some("me")) && !differs(Some("someone"), None));
    }
}
