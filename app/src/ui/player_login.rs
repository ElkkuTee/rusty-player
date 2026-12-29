use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*};

use super::shell::Shell;
use super::zoom::px;
use super::{Model, label, theme};
use engine::backend::{OnPhone, Request};
use engine::player::Health;

const STALE: std::time::Duration = std::time::Duration::from_secs(60);

pub(super) struct Waiting {
    since: std::time::Instant,
    context: Option<String>,
    uris: Vec<String>,
    track: String,
}

const HOW: &str = "Try again in Settings > Account, or sign in there again.";

const OTHER_ACCOUNT: &str = "The player uses another Spotify account than your library. Sign in again in Settings > Account.";

impl Model {
    pub(super) fn player_signed_out(&self) -> bool {
        self.remote.is_none() && self.playback.health == Health::Running && self.playback.logged_in == Some(false)
    }

    pub(super) fn other_account(&mut self, other: bool, cx: &mut Context<Self>) {
        let told = std::mem::replace(&mut self.playback.other_account, other);
        if other && !told {
            self.show_notice(OTHER_ACCOUNT.into(), cx);
        }
    }

    pub(super) fn hold_song(&mut self, context: Option<String>, uris: Vec<String>, track: String) {
        self.waiting = Some(Waiting { since: std::time::Instant::now(), context, uris, track });
        if self.player_signed_out() && self.playback.pairing_ended && !self.playback.other_account {
            self.card_action(Request::PairPlayer);
        }
    }

    pub(super) fn tell_if_waiting(&mut self, cx: &mut Context<Self>) {
        if self.plays_files() {
            return;
        }
        if self.needs_setup() {
            self.show_notice("The player needs your help first. Look at Settings > Account".into(), cx);
        } else if self.waiting.is_some() && self.playback.other_account {
            self.show_notice(OTHER_ACCOUNT.into(), cx);
        } else if self.waiting.is_some() {
            self.show_notice("Connecting the player. Your song starts by itself".into(), cx);
        }
    }

    pub(super) fn play_waiting(&mut self) {
        if self.player_ready()
            && let Some(Waiting { since, context, uris, track }) = self.waiting.take()
            && since.elapsed() < STALE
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

    /// What the row in the settings says, whether that is good news, and whether trying again can help.
    fn player_state(&self) -> (String, bool, Option<Request>) {
        if !engine::mobile() {
            let on = self.playback.logged_in == Some(true);
            let failed = self.playback.logged_in == Some(false) && self.playback.pairing_ended;
            let retry = match self.playback.other_account || failed && self.setup.tried_again {
                true => Some(Request::PlayerSignIn),
                false => failed.then_some(Request::PairPlayer),
            };
            return (self.login_state(), on, retry);
        }
        match self.on_phone {
            OnPhone::Ready => ("Connected".into(), true, None),
            OnPhone::Failed(why) => (why.into(), false, Some(Request::PairPlayer)),
            OnPhone::Off if !self.signed_in() => ("Connects when you sign in".into(), false, None),
            OnPhone::Off | OnPhone::Starting => ("Connecting".into(), false, None),
        }
    }

    fn login_state(&self) -> String {
        match self.playback.logged_in {
            Some(true) => "Connected".into(),
            _ if self.playback.other_account => OTHER_ACCOUNT.into(),
            Some(false) if self.playback.pairing_ended => self.login_trouble(),
            _ if self.open_step().is_some() => "Not connected".into(),
            _ => "Connecting".into(),
        }
    }
}

impl Shell {
    pub(super) fn player_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (state, signed_in, retry) = self.model.read(cx).player_state();
        super::settings::row("Player", "")
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.))
                    .min_w_0()
                    .when(signed_in, |d| d.child(super::icon("check", 16., theme::accent())))
                    .child(label(state, 14., FontWeight::SEMIBOLD, if signed_in { theme::accent() } else { theme::soft() }).min_w_0()),
            )
            .children(retry.map(|how| {
                let text = if matches!(how, Request::PlayerSignIn) { "Sign in again" } else { "Try again" };
                super::setup::button("player-login", text, false).debug_selector(|| "player-login".into()).flex_none().self_center().on_click(cx.listener(move |this, _, _, cx| {
                    this.model.update(cx, |m, cx| {
                        m.setup.tried_again = true;
                        m.card_action(how.clone());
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
    use engine::backend::Msg;
    use engine::player::Event;
    use engine::player::soloist::Update;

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
            let started = std::iter::from_fn(|| rx.try_recv().ok()).filter(|r| matches!(r, Request::PlayIn(o) if o.track == "spotify:track:a")).count();
            assert_eq!(started, 1);
            m.handle(login(true), cx);
            assert!(!std::iter::from_fn(|| rx.try_recv().ok()).any(|r| matches!(r, Request::PlayIn(_))), "it starts once");
        });
    }

    #[gpui::test]
    fn a_phone_says_how_its_own_player_does(cx: &mut gpui::TestAppContext) {
        engine::PRETEND.set(Some((411., 891.)));
        let (tx, _rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        model.update(cx, |m, cx| {
            let state = |m: &Model| {
                let (says, on, retry) = m.player_state();
                (says, on, retry.is_some())
            };
            assert_eq!(state(m), ("Connects when you sign in".into(), false, false));
            m.handle(Msg::Auth { signed_in: true, error: None }, cx);
            m.handle(Msg::OnPhone(OnPhone::Starting), cx);
            assert_eq!(state(m), ("Connecting".into(), false, false));
            m.handle(Msg::OnPhone(OnPhone::Ready), cx);
            assert_eq!(state(m), ("Connected".into(), true, false));
            m.handle(Msg::OnPhone(OnPhone::Failed("No internet")), cx);
            assert_eq!(state(m), ("No internet".into(), false, true), "and offers another try");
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

    #[gpui::test]
    fn a_player_that_cannot_connect_offers_the_browser(cx: &mut gpui::TestAppContext) {
        let (tx, _rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        model.update(cx, |m, cx| {
            m.handle(Msg::Player(Update::Health(Health::Running)), cx);
            m.handle(login(false), cx);
            assert!(m.player_state().2.is_none(), "it is still trying by itself");
            m.handle(Msg::Player(Update::PairingEnded(None)), cx);
            assert!(matches!(m.player_state().2, Some(Request::PairPlayer)));
            m.setup.tried_again = true;
            assert!(matches!(m.player_state().2, Some(Request::PlayerSignIn)), "trying again did not help");
            m.card_action(Request::PlayerSignIn);
            assert!(m.player_state().2.is_none(), "the browser is open now");
            m.handle(Msg::PlayerSignInFailed, cx);
            assert!(m.player_state().2.is_some(), "and it can be opened again");
        });
    }

    #[gpui::test]
    fn a_player_on_another_account_plays_nothing_and_says_so(cx: &mut gpui::TestAppContext) {
        let (tx, rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        model.update(cx, |m, cx| {
            m.handle(Msg::Player(Update::Health(Health::Running)), cx);
            m.handle(Msg::Player(Update::OtherAccount(true)), cx);
            m.handle(login(false), cx);
            assert_eq!(m.notice.as_deref(), Some(OTHER_ACCOUNT), "it says so at once");
            m.notice = None;
            while rx.try_recv().is_ok() {}
            m.play_in(Some("spotify:playlist:p".into()), Vec::new(), "spotify:track:a".into());
            m.tell_if_waiting(cx);
            assert_eq!(m.notice.as_deref(), Some(OTHER_ACCOUNT), "a click says it again");
            assert_eq!(m.login_state(), OTHER_ACCOUNT);
            assert!(rx.try_recv().is_err(), "nothing plays through the wrong account");
            m.handle(Msg::Player(Update::OtherAccount(false)), cx);
            m.handle(login(true), cx);
            assert!(std::iter::from_fn(|| rx.try_recv().ok()).any(|r| matches!(r, Request::PlayIn(_))), "the song starts after the switch");
            assert_eq!(m.login_state(), "Connected");
        });
    }
}
