//! Spotify's own DJ. Spotify picks the songs, and the app starts it and lets it go on to its next genre.
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div};

use super::zoom::px;
use super::{Model, icon, theme};
use engine::backend::Request;
use engine::start::Order;

pub(super) const DJ: &str = "spotify:playlist:37i9dQZF1EYkqdzj48dyYq";
const NOT_SWITCHED: &str = "The DJ did not go on to another genre. Try again in a moment";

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
        self.plays_dj() && self.playback.playing() && self.playback.item.as_ref().is_none_or(|i| i.name().is_empty())
    }

    pub fn switching_genre(&self) -> bool {
        self.switching_genre
    }

    pub fn switch_genre(&mut self) {
        if self.plays_dj() && !std::mem::replace(&mut self.switching_genre, true) {
            self.forget_start();
            self.request(Request::SwitchGenre);
        }
    }

    pub(super) fn genre_switched(&mut self, switched: bool, cx: &mut Context<Self>) {
        self.switching_genre = false;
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
    use engine::player::{Command, Health, Status};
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
            m.switch_genre();
            m.switch_genre();
            assert_eq!(std::iter::from_fn(|| rx.try_recv().ok()).filter(|r| matches!(r, Request::SwitchGenre)).count(), 1);
            m.handle(Msg::GenreSwitched(true), cx);
            assert!(m.notice.is_none() && !m.switching_genre());
            m.switch_genre();
            m.handle(Msg::GenreSwitched(false), cx);
            assert_eq!(m.notice.take().as_deref(), Some(NOT_SWITCHED));
        });
    }
}
