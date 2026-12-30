use std::time::Duration;

use gpui::{AnyElement, ClipboardItem, Context, Entity, Focusable, FontWeight, IntoElement, ParentElement, SharedString, Stateful, Styled, div, img, prelude::*};

use super::layouts::parts::Spot;
use super::menu::slide;
use super::shell::Shell;
use super::text_input::{InputEvent, TextInput};
use super::zoom::px;
use super::{Model, icon, label, theme};
use super::touch::Hot as _;
use engine::backend::{Msg, Request};
use engine::jam::auth::Plan;
use engine::nav::Route;
use engine::player::Health;
use engine::setup::{self, Status, Step};
use engine::store::Prefs;
use engine::web_api::auth::{self, REDIRECT_URI};

const COPIED_FOR: Duration = Duration::from_secs(2);
const FIELD_W: f32 = 220.;
const ID_FIELD_W: f32 = 290.;
const WAITING: &str = "Waiting for your browser";
const BAD_ID: &str = "A Client ID is 32 letters and digits (0–9, a–f).";
const BAD_KEY: &str = "That doesn't look like a player key. Use the Copy button on Spotify's key page.";
const BAD_CODE: &str = "That isn't an invite code. Copy the whole code your friend sent.";
const INVITE_CODE: &str = "Invite code";
const PAGE_W: f32 = 560.;
const CARD_PAD: f32 = 20.;
const PICTURE_SCALE: f32 = 0.85;

struct Picture {
    path: &'static str,
    size: (f32, f32),
}

const CREATE_BUTTON: Picture = Picture { path: "setup/dashboard-create.png", size: (860., 144.) };
const CREATE_FORM: Picture = Picture { path: "setup/create-form.png", size: (830., 724.) };
const CLIENT_ID: Picture = Picture { path: "setup/client-id.png", size: (640., 340.) };
const KEY_BUTTON: Picture = Picture { path: "setup/dashboard-key.png", size: (860., 144.) };
const PLAYER_KEY: Picture = Picture { path: "setup/player-key.png", size: (840., 352.) };

fn picture(shown: &Picture, room: f32) -> gpui::Img {
    let scale = (room / shown.size.0).min(PICTURE_SCALE);
    img(shown.path).debug_selector(|| "setup-picture".into()).w(px(shown.size.0 * scale)).h(px(shown.size.1 * scale)).flex_none().rounded(px(14.))
}

/// The two ways in. Someone with an invite code uses the Spotify app of a friend.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Way {
    Own,
    Friend,
}

/// What someone does in one go. The first screen after the start shows all of them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Stage {
    Account,
    Keys,
    Code,
    Allow,
    PlayerKey,
}

impl Way {
    pub(super) fn stages(self) -> &'static [Stage] {
        match (self, engine::mobile()) {
            (Way::Own, _) => &[Stage::Account, Stage::Keys, Stage::Allow],
            (Way::Friend, true) => &[Stage::Code, Stage::Allow],
            (Way::Friend, false) => &[Stage::Code, Stage::Allow, Stage::PlayerKey],
        }
    }
}

impl Stage {
    fn done(self, s: Status) -> bool {
        let key = engine::mobile() || s.key && s.player;
        match self {
            Stage::Account => s.account,
            Stage::Keys => s.client_id && key,
            Stage::Code => s.client_id,
            Stage::Allow => s.signed_in,
            Stage::PlayerKey => key,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Stage::Account => "Sign in with Spotify",
            Stage::Keys if engine::mobile() => "Make your key on Spotify's page",
            Stage::Keys => "Make your keys on Spotify's page",
            Stage::Code => "Copy the code your friend sent",
            Stage::Allow => "Allow access",
            Stage::PlayerKey => "Make your player key",
        }
    }

    fn about(self, way: Way) -> &'static str {
        match self {
            Stage::Account => "You need Premium.",
            Stage::Keys if engine::mobile() => "Paste the address and press Save. Then copy the Client ID, and the app fills it in.",
            Stage::Keys => "Paste the address and press Save. Then copy both keys, and the app fills them in.",
            Stage::Code => "The app finds it by itself.",
            Stage::Allow if way == Way::Friend => "Your friend has to add you on Spotify's page first.",
            Stage::Allow => "The last step.",
            Stage::PlayerKey => "Copy it on Spotify's page, and the app fills it in.",
        }
    }
}

#[derive(Default)]
pub struct State {
    pub(super) status: Status,
    pub(super) editing: Option<Step>,
    installing: Option<f32>,
    install_error: Option<String>,
    saving_key: bool,
    key_error: Option<String>,
    id_error: bool,
    pub signing_in: bool,
    copied: bool,
    pub(super) begun: bool,
    /// Someone went back to the first screen, or to an earlier step.
    at_start: bool,
    again: Option<Stage>,
    /// The last step was just done.
    just_in: bool,
    found_id: Option<String>,
    found_key: Option<String>,
    paste_error: Option<&'static str>,
    /// This key is saved as soon as the player is there.
    key_waits: Option<String>,
    pub(super) help: bool,
    inviting: bool,
    /// Connecting the player once more did not help.
    pub(super) tried_again: bool,
    free: bool,
    unsure: bool,
    account_error: Option<String>,
    pub(super) shown: Option<Stage>,
}

/// What someone sees when they open the app.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Door {
    Welcome,
    Setup(Step),
    NeedsPremium,
    /// Everything is ready.
    Done,
    App,
}

impl State {
    #[cfg(test)]
    pub(super) fn begin(&mut self) {
        self.begun = true;
    }

    #[cfg(test)]
    pub(super) fn forget_waiting_key(&mut self) {
        (self.key_waits, self.installing) = (None, None);
    }

    fn install_label(&self, idle: &'static str) -> SharedString {
        match self.installing {
            Some(done) => format!("Downloading {}%", (done * 100.) as u32).into(),
            None => idle.into(),
        }
    }

    pub fn update_button(&self) -> SharedString {
        self.install_label("Update player")
    }

    pub fn install_error(&self) -> Option<&str> {
        self.install_error.as_deref()
    }
}

impl Model {
    pub(super) fn steps(&self) -> Status {
        let mut s = self.setup.status;
        s.signed_in = self.playback.signed_in != Some(false);
        s.account = s.account || s.signed_in;
        match self.playback.health {
            Health::NotInstalled => s.player = false,
            Health::NoKey => s.key = false,
            Health::Running => (s.player, s.key) = (true, true),
            _ => {}
        }
        s
    }

    pub fn open_step(&self) -> Option<Step> {
        self.steps().open_step()
    }

    /// Nothing is left to set up. While the app starts this is true before the sign-in is checked.
    pub(super) fn has_spotify(&self) -> bool {
        self.open_step().is_none()
    }

    pub(super) fn signing_in(&self) -> bool {
        matches!(self.door(), Door::Setup(_))
    }

    pub(super) fn leads_to(&self, spot: Spot) -> bool {
        match spot {
            Spot::Home | Spot::Settings => true,
            Spot::Drift => self.has_spotify(),
            Spot::Library | Spot::NextUp => !self.signing_in(),
        }
    }

    pub(super) fn door(&self) -> Door {
        let begun = self.setup.begun || self.setup.status.account || self.setup.status.client_id;
        match self.open_step() {
            None if self.setup.just_in => Door::Done,
            None => Door::App,
            Some(_) if self.prefs.without_spotify => Door::App,
            Some(_) if self.setup.free => Door::NeedsPremium,
            Some(step) if begun && !self.setup.at_start => Door::Setup(step),
            Some(_) => Door::Welcome,
        }
    }

    pub(super) fn way(&self) -> Way {
        if self.prefs.with_code { Way::Friend } else { Way::Own }
    }

    /// Someone with a code can't fix the list of the app themselves.
    pub(super) fn explain_sign_in(&self, error: String) -> String {
        match self.prefs.with_code && error == engine::backend::NOT_ON_THE_LIST {
            true => "Your friend has to add your account on Spotify's page first. Then try again.".into(),
            false => error,
        }
    }

    /// The step that someone is at now.
    pub(super) fn stage(&self) -> Stage {
        let (stages, steps) = (self.way().stages(), self.steps());
        let next = stages.iter().copied().find(|s| !s.done(steps)).unwrap_or(stages[stages.len() - 1]);
        self.setup.again.filter(|again| stages.contains(again)).unwrap_or(next)
    }

    /// Opens the steps with the code of a friend.
    pub(super) fn begin_with_code(&mut self) {
        (self.setup.begun, self.setup.at_start, self.setup.free) = (true, false, false);
        (self.prefs.without_spotify, self.prefs.with_code) = (false, true);
        self.prefs.save();
        self.refresh_setup();
    }

    fn step_back(&mut self) {
        let stages = self.way().stages();
        self.setup.paste_error = None;
        match stages.iter().position(|&s| s == self.stage()) {
            Some(at) if at > 0 => self.setup.again = Some(stages[at - 1]),
            _ => (self.setup.again, self.setup.at_start) = (None, true),
        }
    }

    pub(super) fn start_listening(&mut self) {
        self.setup.just_in = false;
        self.go_to = Some(Route::Home);
    }

    /// Whether this step waits for something that is copied somewhere else.
    pub(super) fn waits_for_copy(&self) -> bool {
        matches!(self.stage(), Stage::Keys | Stage::Code | Stage::PlayerKey)
    }

    /// Takes what this step waits for from the clipboard. True when there was something new.
    pub(super) fn take_copied(&mut self, copied: &str) -> bool {
        let copied = copied.trim();
        let (id, key) = match self.stage() {
            Stage::Keys => (auth::parse_client_id(copied), if engine::mobile() { None } else { setup::parse_key(copied) }),
            Stage::Code => (setup::parse_invite(copied), None),
            Stage::PlayerKey => (None, setup::parse_key(copied)),
            Stage::Account | Stage::Allow => (None, None),
        };
        let new_id = id.is_some() && id != self.setup.found_id;
        let new_key = key.is_some() && key != self.setup.found_key.as_deref();
        if new_id {
            self.setup.found_id = id;
        }
        if new_key {
            self.setup.found_key = key.map(str::to_owned);
            self.setup.key_error = None;
        }
        if new_id || new_key {
            self.setup.paste_error = None;
        }
        new_id || new_key
    }

    fn paste(&mut self, copied: &str) {
        let had = (self.setup.found_id.is_some(), self.setup.found_key.is_some());
        if !self.take_copied(copied) {
            self.setup.paste_error = match self.stage() {
                Stage::Code if !had.0 => Some(BAD_CODE),
                Stage::Keys if !had.0 => Some(BAD_ID),
                Stage::Keys | Stage::PlayerKey if !had.1 => Some(BAD_KEY),
                _ => None,
            };
        }
    }

    /// Whether everything this step needs was copied or is there from before.
    fn ready(&self) -> bool {
        let steps = self.steps();
        let id = steps.client_id || self.setup.found_id.is_some();
        let key = engine::mobile() || steps.key || self.setup.found_key.is_some();
        match self.stage() {
            Stage::Keys => id && key,
            Stage::Code => id,
            Stage::PlayerKey => key,
            Stage::Account | Stage::Allow => false,
        }
    }

    fn save_found(&mut self) {
        let stage = self.stage();
        self.setup.again = None;
        if let Some(id) = self.setup.found_id.take() {
            self.save_client_id(&id);
        }
        if stage != Stage::Code
            && let Some(key) = self.setup.found_key.take()
        {
            self.save_key(key);
        }
    }

    /// Opens the tutorial, and the browser with it when nobody has signed in yet.
    pub(super) fn begin_spotify(&mut self) {
        let from_start = std::mem::take(&mut self.setup.at_start);
        (self.setup.begun, self.setup.free) = (true, false);
        if from_start && self.prefs.with_code {
            // The Client ID of the friend is no use for an own setup.
            (self.prefs.with_code, self.prefs.client_id) = (false, None);
            self.request(Request::ClientIdChanged);
        }
        self.prefs.with_code &= self.prefs.client_id.is_some();
        self.prefs.without_spotify = false;
        self.prefs.save();
        self.refresh_setup();
        if self.open_step() == Some(Step::Account) {
            self.meet();
        }
    }

    pub(super) fn go_without_spotify(&mut self) {
        self.setup.begun = false;
        self.setup.free = false;
        self.prefs.without_spotify = true;
        self.prefs.save();
        self.go_to = Some(Route::Home);
    }

    /// Someone who made their app before signs in once for everything.
    fn meet(&mut self) {
        if self.setup.status.client_id {
            self.sign_in();
            return;
        }
        self.setup.signing_in = true;
        self.setup.unsure = false;
        self.setup.account_error = None;
        self.request(Request::Meet);
    }

    fn met(&mut self, met: Result<Plan, String>) {
        self.setup.signing_in = false;
        self.setup.unsure = met == Ok(Plan::Unknown);
        self.setup.free = met == Ok(Plan::Free);
        self.setup.account_error = met.err();
        self.setup.status = setup::status();
    }

    pub(super) fn signed_in_by_hand(&mut self) {
        self.setup.again = None;
        self.setup.just_in |= self.setup.begun && self.open_step().is_none();
    }

    pub(super) fn forget_everything(&mut self) {
        if self.prefs.start_with_windows {
            engine::system::set(false);
        }
        Prefs::default().save();
        engine::look::forget_picture();
        let mut fresh = Self::new(self.requests.clone());
        fresh.prefs = Prefs::default();
        std::mem::swap(&mut fresh.covers, &mut self.covers);
        (fresh.window_active, fresh.notice_seq) = (self.window_active, self.notice_seq);
        fresh.playback.signed_in = Some(false);
        fresh.go_to = Some(Route::Home);
        *self = fresh;
        self.fx_changed();
        self.request(Request::ForgetEverything);
    }

    pub fn refresh_setup(&mut self) {
        let saved = Prefs::load().client_id;
        if saved.is_some() && saved != self.prefs.client_id {
            self.prefs.client_id = saved;
            self.request(Request::ClientIdChanged);
        }
        let had_player = self.setup.status.player;
        self.setup.status = setup::status();
        if !engine::MOBILE && matches!(self.door(), Door::Setup(_)) && !self.setup.status.player && self.setup.install_error.is_none() && !engine::web_api::offline() {
            self.install_player();
        }
        if !had_player && self.setup.status.player && self.playback.health == Health::NotInstalled {
            self.request(Request::RestartPlayer);
        }
    }

    pub fn card_action(&mut self, request: Request) {
        match request {
            Request::InstallPlayer => self.install_player(),
            again @ (Request::PairPlayer | Request::PlayerSignIn) => {
                self.playback.pairing_ended = false;
                self.request(again);
            }
            r => self.request(r),
        }
    }

    fn install_player(&mut self) {
        if self.setup.installing.is_none() {
            self.setup.installing = Some(0.);
            self.setup.install_error = None;
            self.request(Request::InstallPlayer);
        }
    }

    fn save_client_id(&mut self, text: &str) -> bool {
        let Some(id) = auth::parse_client_id(text) else {
            self.setup.id_error = true;
            return false;
        };
        self.setup.id_error = false;
        self.setup.editing = None;
        if setup::set_client_id(&mut self.prefs, id) {
            self.playback.signed_in = Some(false);
            self.playback.auth_error = None;
            self.request(Request::ClientIdChanged);
            self.go_to = Some(Route::Home);
        }
        self.setup.status = setup::status();
        true
    }

    fn save_key(&mut self, key: String) -> bool {
        if self.setup.saving_key || self.setup.key_waits.is_some() {
            return false;
        }
        let Some(key) = setup::parse_key(&key).map(str::to_owned) else {
            self.setup.key_error = Some(BAD_KEY.into());
            return false;
        };
        self.setup.key_error = None;
        if !self.steps().player {
            self.setup.key_waits = Some(key);
            self.install_player();
            return true;
        }
        self.setup.saving_key = true;
        self.request(Request::SaveKey(key));
        true
    }

    fn sign_in(&mut self) {
        self.setup.signing_in = true;
        self.playback.pairing_ended = false;
        self.playback.auth_error = None;
        self.request(Request::SignIn);
    }

    pub fn setup_message(&mut self, msg: Msg) {
        match msg {
            Msg::Met(met) => self.met(met),
            Msg::InstallProgress(done) => self.setup.installing = self.setup.installing.map(|_| done),
            Msg::PlayerInstalled(res) => {
                self.setup.installing = None;
                match res {
                    Ok(()) => self.playback.health = Health::Starting,
                    Err(e) => self.setup.install_error = Some(e),
                }
                self.setup.status = setup::status();
                if self.steps().player
                    && let Some(key) = self.setup.key_waits.take()
                {
                    self.save_key(key);
                }
            }
            Msg::KeySaved(res) => {
                self.setup.saving_key = false;
                match res {
                    Ok(()) => {
                        self.playback.health = Health::Starting;
                        self.setup.editing = None;
                    }
                    Err(e) => self.setup.key_error = Some(e),
                }
                self.setup.status = setup::status();
                self.setup.just_in |= self.setup.begun && self.setup.key_error.is_none() && self.open_step().is_none();
            }
            Msg::Forgotten(_) => self.setup.status = setup::status(),
            _ => {}
        }
    }
}

pub struct Inputs {
    pub(super) client_id: Entity<TextInput>,
    key: Entity<TextInput>,
}

impl Inputs {
    pub fn new(cx: &mut Context<Shell>) -> Self {
        let client_id = cx.new(|cx| TextInput::new("Paste your Client ID", cx));
        let key = cx.new(|cx| TextInput::new("Paste your player key", cx).masked());
        cx.subscribe(&client_id, |this, _, ev: &InputEvent, cx| match ev {
            InputEvent::Submit(_) => this.submit_client_id(cx),
            InputEvent::Changed(_) => this.edit_setup(cx, |m| m.setup.id_error = false),
            
        })
        .detach();
        cx.subscribe(&key, |this, _, ev: &InputEvent, cx| match ev {
            InputEvent::Submit(_) => this.submit_key(cx),
            InputEvent::Changed(_) => this.edit_setup(cx, |m| m.setup.key_error = None),
            
        })
        .detach();
        Self { client_id, key }
    }
}

pub(super) fn button(id: impl Into<gpui::ElementId>, text: impl Into<SharedString>, primary: bool) -> Stateful<gpui::Div> {
    let (bg, over, fg) = if primary {
        (theme::accent(), theme::accent_hi(), theme::on_accent())
    } else {
        (theme::raised(), theme::selected(), theme::text())
    };
    button_in(id, text, bg, over, fg)
}

pub(super) fn quiet_button(id: impl Into<gpui::ElementId>, text: impl Into<SharedString>) -> Stateful<gpui::Div> {
    button_in(id, text, theme::selected(), theme::track(), theme::text())
}

fn button_in(id: impl Into<gpui::ElementId>, text: impl Into<SharedString>, bg: gpui::Rgba, over: gpui::Rgba, fg: gpui::Rgba) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .min_h(px(40.))
        .px(px(18.))
        .py(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .self_start()
        .rounded(px(20.))
        .bg(bg)
        .hot(over)
        .active(|s| s.opacity(0.85))
        .cursor_pointer()
        .child(label(text, 14., FontWeight::BOLD, fg))
}

fn boxed() -> gpui::Div {
    div().flex_1().min_w(px(FIELD_W)).min_h(px(40.)).px(px(12.)).py(px(8.)).flex().items_center().rounded(px(12.)).bg(theme::raised())
}

fn field(input: &Entity<TextInput>, min_w: f32, action: Stateful<gpui::Div>, cx: &gpui::App) -> gpui::Div {
    let focus = input.read(cx).focus_handle(cx);
    let around = boxed().min_w(px(min_w)).when(super::room::phone(), |d| d.min_w_full()).cursor_text().on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| window.focus(&focus, cx));
    div().flex().flex_wrap().items_center().gap(px(8.)).child(around.child(input.clone())).child(action)
}

fn hint(text: impl Into<SharedString>) -> gpui::Div {
    label(text, 14., FontWeight::NORMAL, theme::text_2())
}

fn error(text: impl Into<SharedString>) -> gpui::Div {
    label(text, 13., FontWeight::SEMIBOLD, theme::danger_text())
}

fn link(id: &'static str, text: &'static str, url: &'static str) -> Stateful<gpui::Div> {
    div().id(id).cursor_pointer().child(hint(text).underline()).on_click(move |_, _, cx| super::open_page(url, cx))
}

impl Shell {
    pub(super) fn forget_everything(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.edit_setup(cx, Model::forget_everything);
        self.settings_replaced(cx);
        self.lib_open = false;
        for input in [&self.search, &self.lib_search, &self.inputs.client_id, &self.inputs.key, &self.feedback] {
            input.update(cx, |i, cx| i.set_text("", cx));
        }
    }

    fn edit_setup(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Model)) {
        self.model.update(cx, |m, cx| {
            f(m);
            cx.notify();
        });
    }

    fn submit_client_id(&mut self, cx: &mut Context<Self>) {
        let text = self.inputs.client_id.read(cx).text().to_owned();
        let saved = self.model.update(cx, |m, cx| {
            cx.notify();
            m.save_client_id(&text)
        });
        if saved {
            self.inputs.client_id.update(cx, |i, cx| i.set_text("", cx));
        }
    }

    #[cfg(test)]
    pub(super) fn paste_key(&mut self, key: &str, cx: &mut Context<Self>) {
        self.inputs.key.update(cx, |i, cx| i.set_text(key, cx));
        self.submit_key(cx);
    }

    fn submit_key(&mut self, cx: &mut Context<Self>) {
        let key = self.inputs.key.read(cx).text().to_owned();
        let sent = self.model.update(cx, |m, cx| {
            cx.notify();
            m.save_key(key)
        });
        if sent {
            self.inputs.key.update(cx, |i, cx| i.set_text("", cx));
        }
    }

    fn copy(&mut self, text: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        self.edit_setup(cx, |m| m.setup.copied = true);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = this.update(cx, |this, cx| this.edit_setup(cx, |m| m.setup.copied = false));
        })
        .detach();
    }

    fn toggle_step(&mut self, step: Step, cx: &mut Context<Self>) {
        let open = self.model.read(cx).setup.editing != Some(step);
        let id = self.model.read(cx).prefs.client_id.clone().unwrap_or_default();
        self.inputs.client_id.update(cx, |i, cx| i.set_text(if open && step == Step::ClientId { &id } else { "" }, cx));
        self.inputs.key.update(cx, |i, cx| i.set_text("", cx));
        self.edit_setup(cx, |m| {
            m.setup.editing = open.then_some(step);
            (m.setup.id_error, m.setup.key_error) = (false, None);
        });
    }

    fn id_field(&self, cx: &mut Context<Self>) -> gpui::Div {
        let wrong = self.model.read(cx).setup.id_error;
        let go = button("setup-client-id", "Continue", true).debug_selector(|| "setup-client-id".into()).on_click(cx.listener(|this, _, _, cx| this.submit_client_id(cx)));
        div().flex().flex_col().gap(px(8.)).child(field(&self.inputs.client_id, ID_FIELD_W, go, cx)).when(wrong, |d| d.child(error(BAD_ID)))
    }

    fn key_field(&self, cx: &mut Context<Self>) -> gpui::Div {
        let state = &self.model.read(cx).setup;
        let (saving, failed) = (state.saving_key, state.key_error.clone());
        let save = button("setup-key", if saving { "Saving…" } else { "Save" }, true).on_click(cx.listener(|this, _, _, cx| this.submit_key(cx)));
        div().flex().flex_col().gap(px(8.)).child(field(&self.inputs.key, FIELD_W, save, cx)).children(failed.map(error))
    }

    /// One thing that has to be copied, and whether that has happened.
    fn copied_row(&self, name: &'static str, had: bool, found: bool, cx: &mut Context<Self>) -> gpui::Div {
        // The big button of that page already pastes.
        let alone = name == INVITE_CODE;
        let done = had || found;
        let state = if found { "Found on your clipboard" } else if had { "Saved" } else { "Waiting for you to copy it" };
        let end = if done {
            Some(icon("check", 20., theme::accent()).into_any_element())
        } else {
            (!alone).then(|| quiet_button(("setup-paste", usize::from(name == "Player key")), "Paste")
                .debug_selector(move || format!("setup-paste {name}"))
                .on_click(cx.listener(|this, _, _, cx| {
                    let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
                    this.edit_setup(cx, |m| m.paste(&copied));
                }))
                .into_any_element())
        };
        self.line(name, state).children(end)
    }

    fn line(&self, name: &'static str, value: impl Into<SharedString>) -> gpui::Div {
        div()
            .min_h(px(60.))
            .px(px(16.))
            .py(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(12.))
            .bg(theme::haze())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(label(name, 14., FontWeight::SEMIBOLD, theme::text()))
                    .child(label(value, 14., FontWeight::NORMAL, theme::soft()).truncate()),
            )
    }

    fn stage_lines(&self, stage: Stage, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let m = self.model.read(cx);
        let (state, steps, again) = (&m.setup, m.steps(), m.setup.again == Some(stage));
        let (copied, id, key) = (state.copied, state.found_id.is_some(), state.found_key.is_some());
        let (had_id, had_key) = (steps.client_id && !again, steps.key && !again);
        let address = |cx: &mut Context<Self>| {
            let copy = quiet_button("setup-copy-uri", if copied { "Copied" } else { "Copy" }).on_click(cx.listener(|this, _, _, cx| this.copy(REDIRECT_URI, cx)));
            self.line("Address", REDIRECT_URI).child(copy)
        };
        let lines = match stage {
            Stage::Keys if engine::mobile() => vec![address(cx), self.copied_row("Client ID", had_id, id, cx)],
            Stage::Keys => vec![address(cx), self.copied_row("Client ID", had_id, id, cx), self.copied_row("Player key", had_key, key, cx)],
            Stage::Code => vec![self.copied_row(INVITE_CODE, had_id, id, cx)],
            Stage::PlayerKey => vec![self.copied_row("Player key", had_key, key, cx)],
            Stage::Account | Stage::Allow => Vec::new(),
        };
        lines.into_iter().map(IntoElement::into_any_element).collect()
    }

    /// The one button that goes on: it says what happens next.
    fn stage_button(&self, stage: Stage, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let m = self.model.read(cx);
        let (waiting, ready, steps) = (m.setup.signing_in, m.ready(), m.steps());
        let busy = m.setup.saving_key || m.setup.key_waits.is_some();
        let text: SharedString = match stage {
            Stage::Account | Stage::Allow if waiting => WAITING.into(),
            Stage::Account => "Sign in with Spotify".into(),
            Stage::Allow => "Allow access".into(),
            _ if busy => m.setup.install_label("Saving…"),
            _ if ready => "Continue".into(),
            Stage::Code => "Paste the code".into(),
            Stage::Keys | Stage::PlayerKey => "Open Spotify's page".into(),
        };
        let key_page = stage == Stage::PlayerKey || steps.client_id || m.setup.found_id.is_some();
        button("setup-go", text, true).debug_selector(|| "setup-go".into()).min_h(px(48.)).px(px(24.)).rounded(px(24.)).on_click(cx.listener(move |this, _, _, cx| match stage {
            Stage::Account => this.edit_setup(cx, Model::meet),
            Stage::Allow => this.edit_setup(cx, Model::sign_in),
            _ if busy => {}
            _ if ready => this.edit_setup(cx, Model::save_found),
            Stage::Code => {
                let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
                this.edit_setup(cx, |m| m.paste(&copied));
            }
            Stage::Keys | Stage::PlayerKey => super::open_page(if key_page { setup::KEY_URL } else { setup::DASHBOARD_URL }, cx),
        }))
    }

    fn stage_body(&self, stage: Stage, room: f32, cx: &mut Context<Self>) -> gpui::Div {
        let m = self.model.read(cx);
        let (way, unsure, help) = (m.way(), m.setup.unsure, m.setup.help);
        let trouble = match stage {
            Stage::Account | Stage::Allow => m.setup.account_error.clone().or(m.playback.auth_error.clone()),
            _ => m.setup.paste_error.map(str::to_owned).or(m.setup.key_error.clone()).or(m.setup.install_error.clone()),
        };
        let body = div().flex().flex_col().gap(px(10.));
        if stage == Stage::Account && unsure {
            let answer = |id: &'static str, text: &'static str, yes: bool, cx: &mut Context<Self>| {
                button(id, text, yes).on_click(cx.listener(move |this, _, _, cx| {
                    this.edit_setup(cx, |m| {
                        (m.setup.unsure, m.setup.signing_in) = (false, true);
                        m.request(Request::HasPremium(yes));
                    })
                }))
            };
            let answers = div().flex().gap(px(10.)).child(answer("setup-premium", "Yes", true, cx)).child(answer("setup-free", "No", false, cx));
            return body.child(hint("Do you have Spotify Premium?")).child(answers);
        }
        let pictures: &[&Picture] = match stage {
            Stage::Keys if engine::mobile() => &[&CREATE_BUTTON, &CREATE_FORM, &CLIENT_ID],
            Stage::Keys => &[&CREATE_BUTTON, &CREATE_FORM, &CLIENT_ID, &KEY_BUTTON, &PLAYER_KEY],
            Stage::PlayerKey => &[&KEY_BUTTON, &PLAYER_KEY],
            _ => &[],
        };
        let how = (!pictures.is_empty()).then(|| {
            div()
                .id("setup-help")
                .debug_selector(|| "setup-help".into())
                .min_h(px(44.))
                .flex()
                .items_center()
                .cursor_pointer()
                .child(label(if help { "Hide the pictures" } else { "Show me how" }, 14., FontWeight::SEMIBOLD, theme::accent()))
                .on_click(cx.listener(|this, _, _, cx| this.edit_setup(cx, |m| m.setup.help = !m.setup.help)))
        });
        let terms = (!engine::mobile() && matches!(stage, Stage::Keys | Stage::PlayerKey)).then(|| link("setup-terms", "The player is Spotify's, with Spotify's terms", setup::PLAYER_TERMS));
        body.child(hint(stage.about(way)))
            .children(self.stage_lines(stage, cx))
            .children(trouble.map(error))
            .children(terms)
            .children(how)
            .children(pictures.iter().filter(|_| help).map(|p| picture(p, room)))
    }

    fn change_body(&self, step: Step, cx: &mut Context<Self>) -> gpui::Div {
        let (page, url, input) = match step {
            Step::Key => ("Open key page", setup::KEY_URL, self.key_field(cx)),
            _ => ("Open Spotify dashboard", setup::DASHBOARD_URL, self.id_field(cx)),
        };
        div().flex().flex_col().gap(px(12.)).child(button("setup-page", page, false).on_click(move |_, _, cx| super::open_page(url, cx))).child(input)
    }

    pub(super) fn setup_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (open, way, steps, shown) = {
            let m = self.model.read(cx);
            (m.stage(), m.way(), m.steps(), m.setup.shown)
        };
        if shown != Some(open) {
            self.main_scroll.set_offset(Default::default());
            self.model.update(cx, |m, _| {
                m.setup.shown = Some(open);
                m.setup.help = false;
            });
        }
        let room = (self.main_w - 2. * super::room::page_x()).min(PAGE_W);
        let cards: Vec<AnyElement> = way
            .stages()
            .iter()
            .copied()
            .enumerate()
            .map(|(i, stage)| {
                let current = stage == open;
                let done = !current && stage.done(steps);
                let badge = div().size(px(28.)).flex_none().flex().items_center().justify_center().rounded_full().bg(if current { theme::accent() } else { theme::raised() });
                let badge = if done {
                    badge.child(icon("check", 16., theme::accent()))
                } else {
                    badge.child(label((i + 1).to_string(), 13., FontWeight::BOLD, if current { theme::on_accent() } else { theme::soft() }))
                };
                let head = div()
                    .min_h(px(36.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(badge)
                    .child(label(stage.name(), 17., FontWeight::SEMIBOLD, if current { theme::text() } else { theme::soft() }).flex_1().min_w_0());
                let body = current.then(|| slide(self.stage_body(stage, room - 2. * CARD_PAD, cx).pt(px(8.)), ("setup-body", i), 0., -8.));
                let card = div().flex().flex_col().px(px(CARD_PAD)).py(px(14.));
                let card = if current { theme::liquid(card, theme::skin().card) } else { card };
                card.child(head).children(body).into_any_element()
            })
            .collect();
        let back = quiet_button("setup-back", "Back").debug_selector(|| "setup-back".into()).min_h(px(48.)).px(px(24.)).rounded(px(24.)).on_click(cx.listener(|this, _, _, cx| this.edit_setup(cx, Model::step_back)));
        let title = if way == Way::Friend { "Use an invite code" } else { "Connect Spotify" };
        div()
            .debug_selector(|| "setup".into())
            .flex()
            .flex_col()
            .gap(px(8.))
            .w(px(room))
            .mx_auto()
            .pt(px(super::room::top() + 24.))
            .pb(px(super::room::floor() + 32.))
            .child(self.hello(title).pb(px(12.)))
            .children(cards)
            .child(div().pt(px(12.)).flex().justify_between().gap(px(12.)).when(super::room::phone(), |d| d.flex_col_reverse()).child(back).child(self.stage_button(open, cx)))
            .into_any_element()
    }

    /// The two things to do before a friend can use this person's Client ID.
    pub(super) fn invite_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let (open, copied, id) = (m.setup.inviting, m.setup.copied, m.prefs.client_id.clone().unwrap_or_default());
        let flip = button("invite", if open { "Close" } else { "Show how" }, false).debug_selector(|| "invite".into()).self_center().on_click(cx.listener(|this, _, _, cx| this.edit_setup(cx, |m| m.setup.inviting = !m.setup.inviting)));
        let body = open.then(|| {
            let (page, code) = (setup::friends_page(&id), setup::invite_code(&id));
            let add = quiet_button("invite-add", "Open").on_click(move |_, _, cx| super::open_page(&page, cx));
            let send = quiet_button("invite-copy", if copied { "Copied" } else { "Copy" }).debug_selector(|| "invite-copy".into());
            let shown = code.clone();
            let send = send.on_click(cx.listener(move |this, _, _, cx| this.copy(&code, cx)));
            let steps = div()
                .pt(px(4.))
                .pb(px(14.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(self.line("Add their name and email", "On Spotify's page, up to 5 people").child(add))
                .child(self.line("Send them your code", shown).child(send));
            slide(steps, "invite-body", 0., -8.)
        });
        div().flex().flex_col().child(super::settings::row("Invite a friend", "").child(flip)).children(body).into_any_element()
    }

    pub(super) fn connection_row(&mut self, step: Step, name: &'static str, action: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let editing = self.model.read(cx).setup.editing == Some(step);
        let body = editing.then(|| slide(self.change_body(step, cx).pt(px(8.)).pb(px(8.)), ("settings-body", step as usize), 0., -8.));
        div()
            .flex()
            .flex_col()
            .child(
                super::settings::row(name, "")
                    .child(
                        button(("connection", step as usize), if editing { "Close" } else { action }, false)
                            .self_center()
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_step(step, cx))),
                    ),
            )
            .children(body)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AssetSource as _;

    #[test]
    fn every_picture_is_inside_the_app_in_the_size_it_is_shown() {
        for shown in [CREATE_BUTTON, CREATE_FORM, CLIENT_ID, KEY_BUTTON, PLAYER_KEY] {
            let bytes = crate::assets::Assets.load(shown.path).unwrap().expect(shown.path);
            let side = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as f32;
            assert_eq!((side(16), side(20)), shown.size, "{}", shown.path);
        }
    }
    #[test]
    fn copying_fills_in_the_step_that_waits_for_it() {
        const ID: &str = "0123456789abcdef0123456789abcdef";
        let (tx, rx) = async_channel::unbounded();
        let mut m = Model::new(tx);
        m.prefs = Default::default();
        m.setup.status = Status { account: true, player: true, ..Default::default() };
        (m.playback.signed_in, m.playback.health) = (Some(false), Health::NoKey);
        m.setup.begun = true;
        assert_eq!(m.stage(), Stage::Keys);
        assert!(!m.take_copied(REDIRECT_URI) && !m.take_copied("some words"), "only what it waits for");
        assert!(m.take_copied(&format!(" {ID}\n")) && !m.take_copied(ID) && !m.ready());
        assert!(m.take_copied("spak_a1a1a1a1a1a1a1a1a1a1") && m.ready());
        m.save_found();
        assert_eq!(m.prefs.client_id.as_deref(), Some(ID));
        // Saved at once, or as soon as the player is installed. That depends on the computer that runs the test.
        let sent = std::iter::from_fn(|| rx.try_recv().ok()).any(|r| matches!(r, Request::SaveKey(k) if k.starts_with("spak_")));
        assert!(sent || m.setup.key_waits.as_deref().is_some_and(|k| k.starts_with("spak_")));
    }

    #[test]
    fn a_friends_code_leaves_out_the_first_steps() {
        let (tx, _rx) = async_channel::unbounded();
        let mut m = Model::new(tx);
        m.prefs = Default::default();
        m.setup.status = Status::default();
        m.playback.signed_in = Some(false);
        m.setup.install_error = Some("no download in a test".into());
        m.begin_with_code();
        m.setup.status = Status::default();
        assert_eq!((m.stage(), matches!(m.door(), Door::Setup(_))), (Stage::Code, true));
        assert!(m.take_copied("rusty-0123456789abcdef0123456789abcdef") && m.ready());
        m.setup.status.client_id = true;
        assert_eq!(m.stage(), Stage::Allow);
        m.step_back();
        assert_eq!(m.stage(), Stage::Code, "back shows the step before");
        m.step_back();
        assert_eq!(m.door(), Door::Welcome);
    }
}
