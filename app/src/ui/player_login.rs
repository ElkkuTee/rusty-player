use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*};

use super::shell::Shell;
use super::zoom::px;
use super::{Model, label, theme};
use crate::backend::Request;
use crate::player::Health;

pub(super) struct Waiting {
    context: Option<String>,
    uris: Vec<String>,
    track: String,
}

const HOW: &str = "Open your normal Spotify, click the devices icon near the volume and pick Rusty Player. You only do this once.";

impl Model {
    pub(super) fn player_signed_out(&self) -> bool {
        self.remote.is_none() && self.playback.health == Health::Running && self.playback.logged_in == Some(false)
    }

    pub(super) fn hold_song(&mut self, context: Option<String>, uris: Vec<String>, track: String) {
        self.waiting = Some(Waiting { context, uris, track });
        if self.playback.pairing_ended {
            self.card_action(Request::PairPlayer);
        }
    }

    pub(super) fn tell_if_waiting(&mut self, cx: &mut Context<Self>) {
        if self.waiting.is_some() {
            self.show_notice("Connecting the player. Your song starts by itself".into(), cx);
        }
    }

    pub(super) fn play_waiting(&mut self) {
        if self.playback.logged_in == Some(true)
            && let Some(Waiting { context, uris, track }) = self.waiting.take()
        {
            self.play_in(context, uris, track);
        }
    }

    pub(super) fn pairing_ended(&mut self, why: Option<String>, cx: &mut Context<Self>) {
        self.playback.pairing_ended = true;
        self.playback.pairing_why = why;
        if self.player_signed_out() && self.waiting.take().is_some() {
            self.show_notice(format!("This song can't play yet. {}", self.login_trouble()), cx);
        }
    }

    fn login_trouble(&self) -> String {
        self.playback.pairing_why.as_ref().map_or_else(|| HOW.into(), |why| format!("{HOW} The player says: {why}"))
    }

    fn login_state(&self) -> String {
        match self.playback.logged_in {
            Some(true) => "Signed in".into(),
            Some(false) if self.playback.pairing_ended => self.login_trouble(),
            _ => "Connecting".into(),
        }
    }
}

impl Shell {
    pub(super) fn player_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.read(cx);
        let retry = model.playback.logged_in == Some(false) && model.playback.pairing_ended;
        let (state, signed_in) = (model.login_state(), model.playback.logged_in == Some(true));
        super::settings::row("Player")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_w_0()
                    .when(signed_in, |d| d.child(super::icon("check", 16., theme::accent())))
                    .child(label(state, 14., FontWeight::MEDIUM, if signed_in { theme::accent() } else { theme::soft() }).min_w_0()),
            )
            .children(retry.then(|| {
                super::setup::button("player-login", "Try again", false).flex_none().self_center().on_click(cx.listener(|this, _, _, cx| {
                    this.model.update(cx, |m, cx| {
                        m.card_action(Request::PairPlayer);
                        cx.notify();
                    });
                }))
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Msg;
    use crate::player::Event;
    use crate::player::soloist::Update;

    fn login(logged_in: bool) -> Msg {
        Msg::Player(Update::Event(Event::AuthState { logged_in, is_active: false, device_name: String::new() }))
    }

    #[gpui::test]
    fn a_song_waits_for_the_player_and_then_starts_once(cx: &mut gpui::TestAppContext) {
        let (tx, rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        model.update(cx, |m, cx| {
            m.handle(Msg::Player(Update::Health(Health::Running)), cx);
            m.handle(login(false), cx);
            m.handle(Msg::Player(Update::PairingEnded(None)), cx);
            assert!(m.notice.is_none(), "it stays quiet until you play something");
            while rx.try_recv().is_ok() {}
            m.play_in(Some("spotify:playlist:p".into()), Vec::new(), "spotify:track:a".into());
            assert!(matches!(rx.try_recv(), Ok(Request::PairPlayer)), "it tries to sign in again");
            assert!(rx.try_recv().is_err(), "nothing plays yet");
            m.handle(login(true), cx);
            let started = std::iter::from_fn(|| rx.try_recv().ok()).filter(|r| matches!(r, Request::PlayIn { track, .. } if track == "spotify:track:a")).count();
            assert_eq!(started, 1);
            m.handle(login(true), cx);
            assert!(!std::iter::from_fn(|| rx.try_recv().ok()).any(|r| matches!(r, Request::PlayIn { .. })), "it starts once");
        });
    }

    #[gpui::test]
    fn a_failed_sign_in_says_why(cx: &mut gpui::TestAppContext) {
        let (tx, _rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        model.update(cx, |m, cx| {
            m.handle(Msg::Player(Update::Health(Health::Running)), cx);
            m.handle(login(false), cx);
            m.play_in(Some("spotify:playlist:p".into()), Vec::new(), "spotify:track:a".into());
            m.handle(Msg::Player(Update::PairingEnded(Some("Wrong key".into()))), cx);
            assert!(m.notice.as_ref().is_some_and(|n| n.contains("Wrong key")));
            assert!(m.waiting.is_none());
            assert!(m.login_state().starts_with(HOW));
        });
    }
}
