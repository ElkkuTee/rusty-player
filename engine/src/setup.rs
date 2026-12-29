use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use tokio::io::AsyncWriteExt as _;
use tokio::process::Command;

use crate::player::soloist;
use crate::store::Prefs;
use crate::web_api::auth;
use crate::{secrets, system};

pub const DASHBOARD_URL: &str = "https://developer.spotify.com/dashboard";
pub const KEY_URL: &str = "https://developer.spotify.com/dashboard/soloist";
pub const PLAYER_TERMS: &str = "https://www.spotify.com/legal/end-user-agreement/";
#[cfg(target_os = "windows")]
const DOWNLOAD_URL: &str = "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip";
#[cfg(not(target_os = "windows"))]
const DOWNLOAD_URL: &str = "https://soloist-builds.spotifycdn.com/soloist_release_osx_arm64.tar.gz";
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const KEY_TIMEOUT: Duration = Duration::from_secs(30);
const SHORTEST_KEY: usize = 20;
const TRIES: usize = 12;
const PAUSE: Duration = Duration::from_millis(250);
const PLAYER_BUSY: &str = "Another program is using the player. Close other Rusty Player windows and try again.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Account,
    ClientId,
    Key,
    SignIn,
}

impl Step {
    pub const ALL: &[Step] = if crate::MOBILE {
        &[Step::Account, Step::ClientId, Step::SignIn]
    } else {
        &[Step::Account, Step::ClientId, Step::Key, Step::SignIn]
    };
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Status {
    pub account: bool,
    pub client_id: bool,
    pub player: bool,
    pub key: bool,
    pub signed_in: bool,
}

impl Status {
    pub fn done(self, step: Step) -> bool {
        match step {
            Step::Account => self.account,
            Step::ClientId => self.client_id,
            Step::Key => self.player && self.key,
            Step::SignIn => self.signed_in,
        }
    }

    pub fn open_step(self) -> Option<Step> {
        Step::ALL.iter().copied().find(|&s| !self.done(s))
    }

    pub fn json(self) -> String {
        let player = if self.player { "installed" } else { "missing" };
        format!(
            r#"{{"client_id":{},"player":"{player}","key":{},"signed_in":{}}}"#,
            self.client_id, self.key, self.signed_in
        )
    }
}

pub fn status() -> Status {
    let client_id = auth::client_id().is_some();
    Status {
        account: crate::jam::auth::has_credentials(),
        client_id,
        player: soloist::find_exe().is_some(),
        key: soloist::data_dir().join("credentials").join("api_key").is_file(),
        signed_in: client_id && secrets::load(auth::REFRESH_SECRET).is_some(),
        ..Status::default()
    }
}

pub fn set_client_id(prefs: &mut Prefs, id: String) -> bool {
    let changed = prefs.client_id.as_deref() != Some(id.as_str());
    prefs.client_id = Some(id);
    prefs.save();
    changed
}

fn quiet(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(target_os = "windows")]
    command.creation_flags(soloist::CREATE_NO_WINDOW);
    command.stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    command
}

fn system_tar() -> PathBuf {
    #[cfg(target_os = "windows")]
    return PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32").join("tar.exe");
    #[cfg(not(target_os = "windows"))]
    return PathBuf::from("/usr/bin/tar");
}

fn holds_player(dir: &Path) -> bool {
    dir.join(soloist::EXE_NAME).is_file()
}

async fn unpack_into(archive: &Path, target: &Path) -> Result<()> {
    let stage = target.with_extension(format!("new-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage)?;
    let res = unpack_and_swap(archive, &stage, target).await;
    let _ = std::fs::remove_dir_all(&stage);
    res
}

async fn unpack_and_swap(archive: &Path, stage: &Path, target: &Path) -> Result<()> {
    let status = quiet(&system_tar()).arg("-xf").arg(archive).arg("-C").arg(stage).stdin(Stdio::null()).status().await?;
    if !status.success() {
        bail!("Could not unpack the download");
    }
    let inner = std::fs::read_dir(stage)?.filter_map(|e| Some(e.ok()?.path()));
    let root = std::iter::once(stage.to_owned())
        .chain(inner)
        .find(|d| holds_player(d))
        .context("The download did not contain the player")?;
    let old = target.with_extension(format!("old-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&old);
    let had_old = target.exists();
    if had_old {
        std::fs::rename(target, &old).context("Could not replace the old player; close it and try again")?;
    }
    if let Err(e) = std::fs::rename(&root, target) {
        if had_old {
            let _ = std::fs::rename(&old, target);
        }
        return Err(anyhow!("Could not install the player: {e}"));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

fn remove_old_copies(target: &Path) {
    let (Some(parent), Some(name)) = (target.parent(), target.file_name()) else { return };
    let prefix = format!("{}.old-", name.to_string_lossy());
    for entry in std::fs::read_dir(parent).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

pub fn remove_old_players() {
    if let Some(target) = soloist::install_dir() {
        remove_old_copies(&target);
    }
}

pub async fn download(http: &reqwest::Client, url: &str, to: &Path, progress: &mut impl FnMut(f32)) -> Result<()> {
    let mut res = http.get(url).timeout(DOWNLOAD_TIMEOUT).send().await?.error_for_status()?;
    let total = res.content_length().filter(|&n| n > 0);
    let mut file = tokio::fs::File::create(to).await?;
    let (mut got, mut shown) = (0u64, 0u64);
    while let Some(chunk) = res.chunk().await? {
        file.write_all(&chunk).await?;
        got += chunk.len() as u64;
        if let Some(percent) = total.map(|t| got * 100 / t)
            && percent != shown
        {
            shown = percent;
            progress(percent as f32 / 100.);
        }
    }
    file.flush().await?;
    Ok(())
}

pub async fn install_player(http: &reqwest::Client, mut progress: impl FnMut(f32)) -> Result<()> {
    let target = soloist::install_dir().context("No data folder")?;
    let temp = std::env::temp_dir().join(format!("rusty-player-download-{}", std::process::id()));
    std::fs::create_dir_all(&temp)?;
    let archive = temp.join(DOWNLOAD_URL.rsplit('/').next().unwrap_or_default());
    let res = match download(http, DOWNLOAD_URL, &archive, &mut progress).await {
        Ok(()) => unpack_into(&archive, &target).await,
        Err(e) => Err(anyhow!("Download failed: {e}")),
    };
    let _ = std::fs::remove_dir_all(&temp);
    res
}

pub fn parse_key(text: &str) -> Option<&str> {
    let key = text.trim();
    let fits = key.len() >= SHORTEST_KEY && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.=+/~".contains(&b));
    (fits && parse_invite(key).is_none()).then_some(key)
}

const INVITE: &str = "rusty-";

/// What a friend types in to use this person's Spotify app.
pub fn invite_code(client_id: &str) -> String {
    format!("{INVITE}{client_id}")
}

/// Finds the Client ID in an invite code, also when a whole message was copied.
pub fn parse_invite(text: &str) -> Option<String> {
    let low = text.to_ascii_lowercase();
    let coded = low.split(|c: char| c.is_whitespace()).find_map(|word| auth::parse_client_id(word.split_once(INVITE)?.1.get(..32)?));
    coded.or_else(|| auth::parse_client_id(text))
}

/// The page where the owner of an app adds the people who may use it.
pub fn friends_page(client_id: &str) -> String {
    format!("{DASHBOARD_URL}/{client_id}/users")
}

fn why_no_key(said: &str, key: &str) -> String {
    let why = said.replace(key, "…").lines().rev().find_map(soloist::trouble);
    why.map_or_else(|| "The player could not save the key. Try again.".into(), |why| format!("The player could not save the key: {why}"))
}

async fn run_key_setup(exe: &Path, data_dir: &Path, key: &str) -> Result<()> {
    for _ in 0..TRIES {
        let mut command = quiet(exe);
        command.arg("setup-api-key").arg("--data-dir").arg(data_dir);
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let mut stdin = child.stdin.take().context("No input to the player")?;
        let written = stdin.write_all(format!("{key}\n").as_bytes()).await;
        drop(stdin);
        let out = tokio::time::timeout(KEY_TIMEOUT, child.wait_with_output()).await.context("The player did not answer")??;
        match out.status.code() {
            Some(0) => return Ok(written?),
            Some(soloist::EXIT_EXPIRED) => bail!("The player has expired. Update it first."),
            _ => {}
        }
        let said = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        if !said.contains("lock") {
            bail!(why_no_key(&said, key));
        }
        tokio::time::sleep(PAUSE).await;
    }
    bail!(PLAYER_BUSY)
}

pub async fn save_key(key: &str) -> Result<()> {
    let exe = soloist::find_exe().context("The player is still downloading. Try again when it is done.")?;
    run_key_setup(&exe, &soloist::data_dir(), key).await
}

async fn remove_folder(dir: &Path) -> bool {
    for _ in 0..TRIES {
        if !dir.exists() || std::fs::remove_dir_all(dir).is_ok() {
            return true;
        }
        tokio::time::sleep(PAUSE).await;
    }
    false
}

async fn remove_player_data(root: &Path) -> Result<()> {
    let soloist = root.join("soloist");
    let folders = if cfg!(target_os = "windows") { vec![soloist.join("data"), soloist.join("cache")] } else { vec![soloist.clone()] };
    for folder in folders {
        if !remove_folder(&folder).await {
            bail!(PLAYER_BUSY);
        }
    }
    let _ = std::fs::remove_dir(soloist);
    Ok(())
}

pub async fn forget_everything() -> Result<()> {
    forget_sign_ins();
    crate::cache::clear();
    remove_player_data(&system::data_root().context("No data folder")?).await
}

#[cfg(target_os = "windows")]
fn use_parent_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

pub fn run_cli(args: &[String]) -> Option<i32> {
    let command = args.first()?.as_str();
    if !matches!(command, "--setup-status" | "--client-id" | "--install-player" | "--forget") {
        return None;
    }
    #[cfg(target_os = "windows")]
    use_parent_console();
    let result = match command {
        "--setup-status" => Ok(status().json()),
        "--client-id" => save_client_id(args.get(1).map(String::as_str)),
        "--forget" => {
            forget_sign_ins();
            Ok("Signed out".into())
        }
        _ => install_from_cli(),
    };
    Some(match result {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(e) => {
            println!("Error: {e}");
            1
        }
    })
}

fn save_client_id(text: Option<&str>) -> Result<String> {
    let id = text.and_then(auth::parse_client_id).context("A Client ID is 32 letters and digits (0-9, a-f)")?;
    if set_client_id(&mut Prefs::load(), id) {
        secrets::delete(auth::REFRESH_SECRET);
    }
    Ok("Client ID saved".into())
}

fn forget_sign_ins() {
    secrets::delete(auth::REFRESH_SECRET);
    crate::jam::auth::forget();
}

fn install_from_cli() -> Result<String> {
    system::data_root().context("No data folder")?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let http = crate::http::client();
    runtime.block_on(install_player(&http, |_| {}))?;
    Ok("Player installed".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("rusty-player-test-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn run<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(future)
    }

    #[test]
    fn the_open_step_is_the_first_one_missing() {
        let mut s = Status::default();
        assert_eq!(s.open_step(), Some(Step::Account));
        s.account = true;
        assert_eq!(s.open_step(), Some(Step::ClientId));
        s.client_id = true;
        assert_eq!(s.open_step(), Some(Step::Key));
        s.key = true;
        assert_eq!(s.open_step(), Some(Step::Key), "the player has to be there too");
        s.player = true;
        assert_eq!(s.open_step(), Some(Step::SignIn));
        s.signed_in = true;
        assert_eq!(s.open_step(), None);
        s.player = false;
        assert_eq!(s.open_step(), Some(Step::Key), "a returning user sees the missing step");
    }

    #[test]
    fn an_invite_code_is_found_in_a_message() {
        const ID: &str = "0123456789abcdef0123456789abcdef";
        let code = invite_code(ID);
        assert_eq!(parse_invite(&code).as_deref(), Some(ID));
        assert_eq!(parse_invite(&format!("Here you go: {}!\nHave fun", code.to_uppercase())).as_deref(), Some(ID));
        assert_eq!(parse_invite(ID).as_deref(), Some(ID), "the bare Client ID works too");
        assert_eq!((parse_invite("rusty-player"), parse_invite("rusty-ä"), parse_invite("")), (None, None, None));
        assert_eq!(parse_key(&code), None, "a code is no player key");
    }

    #[test]
    fn status_prints_as_json() {
        let s = Status { client_id: true, signed_in: true, ..Status::default() };
        assert_eq!(s.json(), r#"{"client_id":true,"player":"missing","key":false,"signed_in":true}"#);
        let v: serde_json::Value = serde_json::from_str(&Status { player: true, ..s }.json()).unwrap();
        assert_eq!(v["player"], "installed");
    }

    #[cfg(target_os = "windows")]
    fn stub(dir: &Scratch, name: &str, script: &str) -> PathBuf {
        let file = dir.0.join(format!("{name}.cmd"));
        std::fs::write(&file, format!("@echo off\r\n{}\r\n", script.replace('\n', "\r\n"))).unwrap();
        file
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn a_new_key_waits_for_the_player_to_let_go() {
        let dir = Scratch::new("key");
        let saved = dir.0.join("saved.txt");
        let first_locked = stub(
            &dir,
            "locked-once",
            "set /p KEY=\nif not exist \"%~3\\tried.txt\" (\necho x> \"%~3\\tried.txt\"\necho Error: cannot lock data directory 1>&2\nexit /b 1\n)\n>\"%~3\\saved.txt\" echo %KEY%",
        );
        let refuses = stub(&dir, "refuses", "set /p KEY=\necho Error: cannot write %KEY% 1>&2\nexit /b 1");
        run(async {
            run_key_setup(&first_locked, &dir.0, "spak_new").await.unwrap();
            assert_eq!(std::fs::read_to_string(&saved).unwrap().trim(), "spak_new");
            let why = run_key_setup(&refuses, &dir.0, "spak_other").await.unwrap_err().to_string();
            assert!(why.contains("cannot write") && !why.contains("spak_other"), "it says why without the key: {why}");
        });
    }

    #[test]
    fn only_something_like_a_key_is_sent_to_the_player() {
        let key = format!("spak_{}", "a1".repeat(16));
        assert_eq!(parse_key(&format!("  {key}\n")), Some(key.as_str()));
        for bad in ["", "abc", "0123456789abcdef0123456789abcdef", "http://127.0.0.1:8989/login", "two words that are long enough"] {
            assert_eq!(parse_key(bad), None, "{bad}");
        }
    }

    #[test]
    fn deleting_everything_leaves_other_folders_alone() {
        let dir = Scratch::new("forget");
        for name in ["soloist/data/credentials", "soloist/cache/cache", "Rusty Player/soloist", "other"] {
            std::fs::create_dir_all(dir.0.join(name)).unwrap();
        }
        std::fs::write(dir.0.join("soloist/data/credentials/api_key"), "x").unwrap();
        run(async {
            remove_player_data(&dir.0).await.unwrap();
            assert!(!dir.0.join("soloist").exists());
            assert!(dir.0.join("Rusty Player/soloist").is_dir() && dir.0.join("other").is_dir());
            remove_player_data(&dir.0).await.unwrap();
        });
    }

    #[test]
    fn old_player_copies_are_removed() {
        let dir = Scratch::new("old");
        for name in ["soloist", "soloist.old-12", "other"] {
            std::fs::create_dir_all(dir.0.join(name)).unwrap();
        }
        remove_old_copies(&dir.0.join("soloist"));
        assert!(dir.0.join("soloist").is_dir() && dir.0.join("other").is_dir());
        assert!(!dir.0.join("soloist.old-12").exists());
    }

    #[test]
    fn a_failed_install_keeps_the_old_player() {
        let dir = Scratch::new("install");
        let target = dir.0.join("player");
        let installed = target.join(soloist::EXE_NAME);
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(&installed, "old").unwrap();
        let pack = |name: &str, file: &str| {
            std::fs::write(dir.0.join(file), "new").unwrap();
            let done = std::process::Command::new(system_tar()).current_dir(&dir.0).args(["-a", "-cf", name, file]).status().unwrap();
            assert!(done.success());
            dir.0.join(name)
        };
        run(async {
            let broken = dir.0.join("broken.zip");
            std::fs::write(&broken, "not an archive").unwrap();
            assert!(unpack_into(&broken, &target).await.is_err());
            assert!(unpack_into(&pack("empty.zip", "readme.txt"), &target).await.is_err());
            assert_eq!(std::fs::read_to_string(&installed).unwrap(), "old");
            unpack_into(&pack("good.zip", soloist::EXE_NAME), &target).await.unwrap();
            assert_eq!(std::fs::read_to_string(&installed).unwrap(), "new");
            let left: Vec<_> = std::fs::read_dir(&dir.0).unwrap().filter_map(|e| Some(e.ok()?.path())).filter(|p| p.is_dir()).collect();
            assert_eq!(left, std::slice::from_ref(&target));
        });
    }
}
