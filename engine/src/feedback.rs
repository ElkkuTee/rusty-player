//! Sends what people write to the makers of the app. Only the text, the version and the kind of device go along.
use std::time::Duration;

use serde_json::json;

/// Where feedback goes: the server in `inbox/`. Without an address the app shows no feedback button, so no release can have one
/// that leads nowhere.
const ADDRESS: Option<&str> = Some("https://rusty-player-feedback.elkkut.workers.dev/feedback");
pub const MOST_LETTERS: usize = 1000;
const PAUSE_MS: f64 = 60. * 60. * 1000.;
/// The server takes one message a minute from everybody together. The app waits that long by itself.
const SHORT_WAIT: Duration = Duration::from_secs(90);
const USUAL_WAIT: Duration = Duration::from_secs(60);
const TRIES: usize = 5;
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// This internet connection has sent enough for now.
    Later(Duration),
    Failed,
}

/// A test build sends to `RUSTY_PLAYER_FEEDBACK` when that is set.
fn address() -> Option<String> {
    let other = if cfg!(debug_assertions) { std::env::var("RUSTY_PLAYER_FEEDBACK").ok() } else { None };
    other.or(ADDRESS.map(str::to_owned))
}

pub fn is_open() -> bool {
    cfg!(any(test, feature = "testing")) || address().is_some()
}

/// How many minutes someone waits before they can send more. A clock that was set back doesn't lock anybody out.
pub fn minutes_left(sent_ms: f64, now_ms: f64) -> Option<u32> {
    let gone = now_ms - sent_ms;
    (sent_ms > 0. && (0. ..PAUSE_MS).contains(&gone)).then(|| minutes((PAUSE_MS - gone) / 1000.))
}

pub fn minutes(seconds: f64) -> u32 {
    (seconds / 60.).ceil().max(1.) as u32
}

fn system() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "Mac",
        "android" => "Android",
        other => other,
    }
}

pub async fn send(http: &reqwest::Client, text: &str) -> Result<(), Refused> {
    let to = address().ok_or(Refused::Failed)?;
    send_to(http, &to, text, SHORT_WAIT).await
}

async fn send_to(http: &reqwest::Client, to: &str, text: &str, short: Duration) -> Result<(), Refused> {
    let body = json!({ "text": text.trim(), "version": env!("CARGO_PKG_VERSION"), "system": system() });
    let mut wait = USUAL_WAIT;
    for _ in 0..TRIES {
        let answer = http.post(to).json(&body).timeout(TIMEOUT).send().await.map_err(|_| Refused::Failed)?;
        if answer.status().is_success() {
            return Ok(());
        }
        if answer.status() != reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(Refused::Failed);
        }
        let asked = answer.headers().get("retry-after").and_then(|v| v.to_str().ok()?.trim().parse().ok());
        wait = asked.map_or(USUAL_WAIT, Duration::from_secs);
        if wait > short {
            break;
        }
        tokio::time::sleep(wait).await;
    }
    Err(Refused::Later(wait))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers one request after another with these codes, and gives back what it was sent.
    fn server(answers: Vec<(u16, Option<&'static str>)>) -> (String, std::thread::JoinHandle<Vec<serde_json::Value>>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let to = format!("http://{}/feedback", server.server_addr().to_ip().unwrap());
        let heard = std::thread::spawn(move || {
            let mut heard = Vec::new();
            for (code, wait) in answers {
                let mut request = server.recv().unwrap();
                heard.push(serde_json::from_reader(request.as_reader()).unwrap());
                let mut answer = tiny_http::Response::empty(code);
                if let Some(wait) = wait {
                    answer.add_header(tiny_http::Header::from_bytes("Retry-After", wait).unwrap());
                }
                request.respond(answer).unwrap();
            }
            heard
        });
        (to, heard)
    }

    #[tokio::test]
    async fn only_the_text_the_version_and_the_device_are_sent() {
        let (to, heard) = server(vec![(201, None)]);
        assert_eq!(send_to(&crate::http::client(), &to, " More moons \n", SHORT_WAIT).await, Ok(()));
        let heard = heard.join().unwrap().remove(0);
        assert_eq!(heard["text"], "More moons");
        let mut names: Vec<&String> = heard.as_object().unwrap().keys().collect();
        names.sort();
        assert_eq!(names, ["system", "text", "version"]);
    }

    #[tokio::test]
    async fn a_busy_minute_is_waited_out() {
        let (to, heard) = server(vec![(429, Some("0")), (429, Some("0")), (200, None)]);
        assert_eq!(send_to(&crate::http::client(), &to, "Hi", SHORT_WAIT).await, Ok(()));
        assert_eq!(heard.join().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn a_long_wait_and_a_broken_server_are_told() {
        let (to, _heard) = server(vec![(429, Some("2400")), (500, None)]);
        let http = crate::http::client();
        assert_eq!(send_to(&http, &to, "Hi", SHORT_WAIT).await, Err(Refused::Later(Duration::from_secs(2400))));
        assert_eq!(send_to(&http, &to, "Hi", SHORT_WAIT).await, Err(Refused::Failed));
        assert_eq!(send_to(&http, "http://127.0.0.1:9/", "Hi", SHORT_WAIT).await, Err(Refused::Failed), "no server at all");
    }

    #[test]
    fn someone_waits_an_hour_and_never_longer() {
        let hour = PAUSE_MS;
        assert_eq!(minutes_left(0., hour), None, "nothing was sent yet");
        assert_eq!(minutes_left(hour, hour), Some(60));
        assert_eq!(minutes_left(hour, hour * 2. - 1.), Some(1));
        assert_eq!(minutes_left(hour, hour * 2.), None);
        assert_eq!(minutes_left(hour * 9., hour), None, "the clock was set back");
    }
}
