use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use reqwest::StatusCode;
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

const LATEST: &str = "https://api.github.com/repos/ElkkuTee/rusty-player/releases/latest";
const DOWNLOADS: &str = "https://github.com/ElkkuTee/rusty-player/releases/download/";
pub const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
#[cfg(target_os = "windows")]
const FILE: &str = "Rusty-Player.exe";
#[cfg(target_os = "macos")]
const FILE: &str = "Rusty-Player-macOS";
#[cfg(target_os = "android")]
const FILE: &str = "Rusty-Player.apk";
#[cfg(target_os = "android")]
const NOT_REPLACED: &str = "The update could not be saved. There may be no space left";
#[cfg(not(target_os = "android"))]
const NOT_REPLACED: &str = "Windows did not let the app replace its file. Download it from github.com/ElkkuTee/rusty-player";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub version: String,
    url: String,
    sha256: String,
}

fn parts(version: &str) -> Option<[u32; 3]> {
    let mut numbers = version.trim_start_matches('v').split('.').map(|n| n.parse().ok());
    let version = [numbers.next()??, numbers.next()??, numbers.next()??];
    numbers.next().is_none().then_some(version)
}

fn found(release: Release, current: &str) -> Option<Found> {
    if parts(&release.tag_name)? <= parts(current)? {
        return None;
    }
    let file = release.assets.into_iter().find(|a| a.name == FILE && a.browser_download_url.starts_with(DOWNLOADS))?;
    let sha256 = file.digest?.strip_prefix("sha256:")?.to_lowercase();
    Some(Found { version: release.tag_name.trim_start_matches('v').to_owned(), url: file.browser_download_url, sha256 })
}

pub async fn check(http: &reqwest::Client) -> Result<Option<Found>> {
    let answer = http.get(LATEST).timeout(CHECK_TIMEOUT).send().await?;
    if answer.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    Ok(found(answer.error_for_status()?.json().await?, env!("CARGO_PKG_VERSION")))
}

fn beside(exe: &Path, ending: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

fn leftovers(exe: &Path) -> [PathBuf; 2] {
    [".new", ".old"].map(|ending| beside(exe, ending))
}

pub fn clean_up(exe: &Path) {
    for file in leftovers(exe) {
        let _ = std::fs::remove_file(file);
    }
    if crate::MOBILE {
        let _ = std::fs::remove_file(exe);
    }
}

fn verify(file: &Path, sha256: &str) -> Result<()> {
    let got: String = Sha256::digest(std::fs::read(file)?).iter().map(|b| format!("{b:02x}")).collect();
    if got != sha256 {
        bail!("The download was damaged. Try again");
    }
    Ok(())
}

/// The file an update takes the place of. Android replaces the app itself, so there the new one only waits.
pub fn place() -> Result<PathBuf> {
    #[cfg(target_os = "android")]
    return crate::phone::update_file();
    #[cfg(not(target_os = "android"))]
    Ok(std::env::current_exe()?)
}

fn swap(new: &Path, exe: &Path, old: &Path) -> std::io::Result<()> {
    let _ = std::fs::remove_file(old);
    if crate::MOBILE {
        return std::fs::rename(new, exe);
    }
    std::fs::rename(exe, old)?;
    std::fs::rename(new, exe).inspect_err(|_| {
        let _ = std::fs::rename(old, exe);
    })
}

pub async fn install(http: &reqwest::Client, found: &Found, exe: &Path, mut progress: impl FnMut(f32)) -> Result<()> {
    let [new, old] = leftovers(exe);
    std::fs::File::create(&new).context(NOT_REPLACED)?;
    let ready = async {
        crate::setup::download(http, &found.url, &new, &mut progress).await.context("The update did not download. Check your connection")?;
        verify(&new, &found.sha256)?;
        swap(&new, exe, &old).context(NOT_REPLACED)
    };
    let done = ready.await;
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done
}

#[cfg(any(test, feature = "testing"))]
impl Found {
    pub fn sample(version: &str) -> Self {
        Self { version: version.into(), url: String::new(), sha256: String::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn release(tag: &str, url: &str, digest: Option<&str>) -> Release {
        let asset = Asset { name: FILE.into(), browser_download_url: url.into(), digest: digest.map(str::to_owned) };
        Release { tag_name: tag.into(), assets: vec![asset] }
    }

    #[test]
    fn only_a_higher_version_from_our_page_is_an_update() {
        let ours = format!("{DOWNLOADS}v0.10.0/{FILE}");
        let digest = Some("sha256:AB");
        assert_eq!(found(release("v0.10.0", &ours, digest), "0.9.9"), Some(Found { version: "0.10.0".into(), url: ours.clone(), sha256: "ab".into() }));
        for tag in ["v0.9.9", "v0.9.8", "nightly", "v1.0", "v1.0.0-beta", "v1.0.0.1"] {
            assert_eq!(found(release(tag, &ours, digest), "0.9.9"), None, "{tag}");
        }
        assert_eq!(found(release("v0.10.0", &ours, None), "0.9.9"), None);
        assert_eq!(found(release("v0.10.0", "https://example.com/Rusty-Player.exe", digest), "0.9.9"), None);
    }

    #[tokio::test]
    async fn an_update_replaces_the_app_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("rusty-player-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (exe, settings) = (dir.join("My Player.exe"), dir.join("prefs.json"));
        std::fs::write(&exe, "first").unwrap();
        std::fs::write(&settings, "mine").unwrap();
        let files = || {
            let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        };
        let text = |path: &Path| std::fs::read_to_string(path).unwrap();

        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/app", server.server_addr());
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let _ = request.respond(tiny_http::Response::from_string("abc"));
            }
        });
        let http = crate::http::client();
        let update = |sha256: &str| Found { version: "9.0.0".into(), url: url.clone(), sha256: sha256.into() };

        let damaged = install(&http, &update("00"), &exe, |_| ()).await;
        assert!(damaged.unwrap_err().to_string().contains("damaged"));
        let unreachable = Found { url: "http://127.0.0.1:1/app".into(), ..update(ABC) };
        assert!(install(&http, &unreachable, &exe, |_| ()).await.is_err());
        assert_eq!((text(&exe).as_str(), files()), ("first", vec!["My Player.exe".to_owned(), "prefs.json".to_owned()]));

        let mut shown = 0.;
        install(&http, &update(ABC), &exe, |done| shown = done).await.unwrap();
        assert_eq!((text(&exe).as_str(), text(&settings).as_str(), shown), ("abc", "mine", 1.));
        assert_eq!(text(&beside(&exe, ".old")), "first");
        clean_up(&exe);
        assert_eq!(files(), ["My Player.exe", "prefs.json"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
