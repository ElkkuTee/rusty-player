//! Spotify's own DJ. Spotify picks the songs, and the app starts it and lets it go on to its next genre.
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div};

use super::zoom::px;
use super::{Model, icon, theme};
use engine::backend::Request;
use engine::player::Entity;

pub(super) const DJ: &str = "spotify:playlist:37i9dQZF1EYkqdzj48dyYq";
const NOT_SWITCHED: &str = "The DJ did not go on to another genre. Try again in a moment";

/// After this long, the button works again whatever happened.
const SWITCH_WITHIN: Duration = Duration::from_secs(10);

/// Whether this is the DJ talking and not a song.
pub(super) fn is_talk(item: &Entity) -> bool {
    item.name().is_empty() || item.artists() == "DJ X" || !item.uri.starts_with("spotify:track:")
}

/// The sign of the DJ, in the place where a list has its cover.
pub(super) fn tile(size: f32) -> AnyElement {
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(theme::corner(size)))
        .bg(theme::dj())
        .flex()
        .items_center()
        .justify_center()
        .child(icon("disc", size * 0.5, theme::bright()))
        .into_any_element()
}

impl Model {
    pub fn play_dj(&mut self) {
        self.play_in(Some(DJ.into()), Vec::new(), String::new());
    }

    pub fn plays_dj(&self) -> bool {
        if self.plays_files() || self.mixing.mix.is_some() {
            return false;
        }
        let heard = self.playback.context.as_ref().map(|c| c.uri.as_str()).filter(|c| !c.is_empty());
        heard.or(self.list.as_ref().and_then(|o| o.context.as_deref())) == Some(DJ)
    }

    /// There is no song while the DJ talks.
    pub fn dj_talks(&self) -> bool {
        self.plays_dj() && self.playback.playing() && self.playback.item.as_ref().is_none_or(is_talk)
    }

    pub fn switching_genre(&self) -> bool {
        self.switching_genre.is_some_and(|t| t.elapsed() < SWITCH_WITHIN)
    }

    /// Each genre begins with the DJ talking. The app's own player tells where that is, so one jump is enough there.
    pub fn switch_genre(&mut self) {
        if !self.plays_dj() || self.switching_genre() {
            return;
        }
        self.forget_start();
        self.switching_genre = Some(Instant::now());
        match self.next_talk().filter(|_| !self.plays_elsewhere()) {
            Some(at) => {
                self.skip(at + 1);
                self.playback.upcoming.clear();
            }
            None => self.request(Request::SwitchGenre),
        }
    }

    fn next_talk(&self) -> Option<usize> {
        let talks = |q: &engine::player::QueueEntry| q.source != "queue" && is_talk(&q.item);
        let coming = &self.playback.upcoming;
        // What the DJ says now can go on in the next entry.
        let from = if self.dj_talks() { coming.iter().position(|q| !talks(q))? } else { 0 };
        coming.iter().skip(from).position(talks).map(|at| from + at)
    }

    pub(super) fn see_dj(&mut self) {
        if self.switching_genre.is_some() && self.dj_talks() {
            self.switching_genre = None;
        }
    }

    pub(super) fn genre_switched(&mut self, switched: bool, cx: &mut Context<Self>) {
        self.switching_genre = None;
        if !switched && self.plays_dj() {
            self.show_notice(NOT_SWITCHED.into(), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::backend::Msg;
    use engine::look::Shuffle;
    use engine::player::{Command, Health, QueueEntry, Status};
    use engine::web_api::library::Track;
    use gpui::AppContext;

    #[gpui::test]
    fn the_dj_starts_plain_and_switches_once_at_a_time(cx: &mut gpui::TestAppContext) {
        let (tx, rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        model.update(cx, |m, cx| {
            (m.playback.health, m.playback.logged_in, m.playback.is_active) = (Health::Running, Some(true), true);
            m.switch_genre();
            assert!(rx.try_recv().is_err(), "without the DJ there is nothing to switch");
            m.pick_shuffle(Shuffle::Fresh);
            m.play_dj();
            let sent: Vec<Request> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
            assert!(sent.iter().any(|r| matches!(r, Request::PlayIn(o) if o.context.as_deref() == Some(DJ) && !o.mixed && o.uris.is_empty())));
            assert!(!sent.iter().any(|r| matches!(r, Request::LoadPage(_) | Request::Player(Command::SetShuffle { enabled: true }))));
            m.playback.status = Status::Playing;
            assert!(m.plays_dj() && m.dj_talks());
            assert_eq!(m.resume().map(|r| (r.title, r.playing)), Some(("DJ X".into(), true)));
            m.switch_genre();
            m.switch_genre();
            assert_eq!(std::iter::from_fn(|| rx.try_recv().ok()).filter(|r| matches!(r, Request::SwitchGenre)).count(), 1);
            m.handle(Msg::GenreSwitched(true), cx);
            assert!(m.notice.is_none() && !m.switching_genre());
            m.switch_genre();
            m.handle(Msg::GenreSwitched(false), cx);
            assert_eq!(m.notice.take().as_deref(), Some(NOT_SWITCHED));
            let entry = |name: &str, uri: &str| QueueEntry { uid: String::new(), source: "context".into(), item: Track { name: name.into(), uri: uri.into(), ..Default::default() }.entity() };
            let coming = || vec![entry("", "spotify:media:1"), entry("Up next", "spotify:media:2"), entry("A", "spotify:track:a"), entry("B", "spotify:track:b"), entry("", "")];
            let skips = || std::iter::from_fn(|| rx.try_recv().ok()).filter(|r| matches!(r, Request::Player(Command::SkipNext))).count();
            m.playback.upcoming = coming();
            m.switch_genre();
            assert_eq!(skips(), 5, "the DJ talks now, so it is the place after the songs");
            assert!(m.switching_genre() && m.playback.upcoming.is_empty());
            m.see_dj();
            m.playback.item = Some(entry("C", "spotify:track:c").item);
            m.playback.upcoming = coming();
            m.switch_genre();
            assert_eq!(skips(), 1);
        });
    }
}
