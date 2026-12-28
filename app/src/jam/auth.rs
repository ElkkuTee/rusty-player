use anyhow::{Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use librespot_core::authentication::Credentials;
use librespot_core::config::SessionConfig;
use librespot_core::error::ErrorKind;
use librespot_core::session::Session;

use crate::secrets;
use crate::web_api::auth::{Leg, SPOTIFY, open_browser};

pub const KEY: &str = "jam";
const LISTEN_ADDR: &str = "127.0.0.1:5588";
/// Librespot picks another id on Android, and Spotify doesn't send people back to `LISTEN_ADDR` for that one.
const CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
const SCOPES: [&str; 3] = ["streaming", "user-read-playback-state", "user-modify-playback-state"];
const STORED_SPOTIFY_CREDENTIALS: i32 = 1;
const PLAN_URL: &str = "https://spclient.wg.spotify.com/melody/v1/product_state?market=from_token";
const PLAN_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
pub const NEEDS_PREMIUM: &str = "Spotify needs Premium";

fn reusable(username: String, auth_data: &[u8]) -> Result<Credentials> {
    Ok(serde_json::from_value(serde_json::json!({
        "username": username,
        "auth_type": STORED_SPOTIFY_CREDENTIALS,
        "auth_data": STANDARD.encode(auth_data),
    }))?)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Plan {
    Premium,
    Free,
    Unknown,
}

fn plan_in(answer: &serde_json::Value) -> Plan {
    match answer["product"].as_str() {
        Some("premium") => Plan::Premium,
        Some(_) => Plan::Free,
        None => Plan::Unknown,
    }
}

/// Asked before anything else, because librespot ends the whole program when a free account connects.
async fn plan(http: &reqwest::Client, access: &str) -> Plan {
    let asked = http.get(PLAN_URL).bearer_auth(access).header("Accept", "application/json").timeout(PLAN_WAIT).send().await;
    let Ok(res) = asked.and_then(reqwest::Response::error_for_status) else { return Plan::Unknown };
    res.json().await.map_or(Plan::Unknown, |answer| plan_in(&answer))
}

async fn connect(credentials: Credentials) -> Result<Session, librespot_core::Error> {
    let session = Session::new(SessionConfig { client_id: CLIENT_ID.into(), ..SessionConfig::default() }, None);
    session.connect(credentials, false).await?;
    Ok(session)
}

pub fn leg() -> Result<Leg> {
    Leg::bind(&SPOTIFY, LISTEN_ADDR, CLIENT_ID, &SCOPES.join(" "))
}

/// Someone who just agreed in the browser, and what they pay for.
pub struct Visitor {
    access: String,
    pub plan: Plan,
}

pub async fn meet(http: &reqwest::Client, leg: Leg) -> Result<Visitor> {
    let access = leg.finish(http, None).await?.access;
    let plan = plan(http, &access).await;
    Ok(Visitor { access, plan })
}

pub async fn finish(http: &reqwest::Client, leg: Leg) -> Result<Session> {
    let visitor = meet(http, leg).await?;
    if visitor.plan == Plan::Free {
        bail!(NEEDS_PREMIUM);
    }
    keep(visitor).await
}

pub async fn keep(Visitor { access, .. }: Visitor) -> Result<Session> {
    let session = connect(Credentials::with_access_token(access)).await?;
    let credentials = reusable(session.username(), &session.auth_data())?;
    secrets::store(KEY, &serde_json::to_string(&credentials)?)?;
    Ok(session)
}

pub fn saved() -> Option<Credentials> {
    serde_json::from_str(&secrets::load(KEY)?).ok()
}

pub async fn session(interactive: bool) -> Result<Session> {
    if let Some(stored) = saved() {
        match connect(stored).await {
            Ok(session) => return Ok(session),
            Err(e) if interactive && e.kind == ErrorKind::PermissionDenied => {}
            Err(e) => return Err(e.into()),
        }
    }
    if !interactive {
        bail!("Jam needs a second Spotify sign-in");
    }
    let leg = leg()?;
    open_browser(leg.url())?;
    finish(&crate::http::client(), leg).await
}

pub fn has_credentials() -> bool {
    secrets::load(KEY).is_some()
}

pub fn forget() {
    secrets::delete(KEY);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_system_signs_in_with_the_id_that_knows_the_way_back() {
        assert_eq!(CLIENT_ID, SessionConfig::default().client_id, "the one librespot uses on a PC");
    }

    #[test]
    fn the_plan_is_only_free_when_spotify_says_so() {
        let plan = |text: &str| plan_in(&serde_json::from_str(text).unwrap());
        assert_eq!(plan(r#"{"product":"premium","catalogue":"premium"}"#), Plan::Premium);
        assert_eq!(plan(r#"{"product":"free"}"#), Plan::Free);
        assert_eq!(plan(r#"{"product":"open"}"#), Plan::Free);
        assert_eq!(plan("{}"), Plan::Unknown);
    }

    #[tokio::test]
    #[ignore = "asks Spotify for the plan of the saved Jam account"]
    async fn the_saved_account_has_a_plan() {
        let session = connect(saved().expect("no saved sign-in")).await.unwrap();
        let access = session.login5().auth_token().await.unwrap().access_token;
        assert_eq!(plan(&crate::http::client(), &access).await, Plan::Premium);
    }

    #[test]
    fn stored_credentials_round_trip() {
        let creds = reusable("user".into(), &[0, 1, 255]).unwrap();
        assert_eq!(creds.username.as_deref(), Some("user"));
        assert_eq!(creds.auth_data, [0, 1, 255]);
        let text = serde_json::to_string(&creds).unwrap();
        assert_eq!(serde_json::from_str::<Credentials>(&text).unwrap(), creds);
    }
}
