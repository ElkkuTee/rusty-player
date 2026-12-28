use std::time::Duration;

use gpui::{AnyElement, ClipboardItem, Context, Entity, FontWeight, IntoElement, ParentElement, SharedString, Stateful, Styled, div, img, prelude::*};

use super::menu::slide;
use super::shell::Shell;
use super::text_input::{InputEvent, TextInput};
use super::zoom::px;
use super::{Model, icon, label, theme};
use crate::backend::{Msg, Request};
use crate::jam::auth::Plan;
use crate::nav::Route;
use crate::player::Health;
use crate::setup::{self, Status, Step};
use crate::store::Prefs;
use crate::web_api::auth::{self, REDIRECT_URI};

const COPIED_FOR: Duration = Duration::from_secs(2);
const FIELD_W: f32 = 220.;
const ID_FIELD_W: f32 = 290.;
const WAITING: &str = "Waiting for your browser";
const BAD_ID: &str = "A Client ID is 32 letters and digits (0–9, a–f).";
const BAD_KEY: &str = "That doesn't look like a player key. Use the Copy button on Spotify's key page.";
const NO_PLAYER: &str = "The player is still downloading. Click Save again when it is done.";
const PAGE_W: f32 = 900.;
const PAGE_SIDES: f32 = 48.;
const CARD_PAD: f32 = 20.;
const INDENT: f32 = 40.;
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
const PICK_DEVICE: Picture = Picture { path: "setup/pick-device.png", size: (900., 268.) };

fn picture(shown: &Picture, room: f32) -> gpui::Img {
    let scale = (room / shown.size.0).min(PICTURE_SCALE);
    img(shown.path).debug_selector(|| "setup-picture".into()).w(px(shown.size.0 * scale)).h(px(shown.size.1 * scale)).flex_none().rounded(px(14.))
}

fn point(number: u8, text: &'static str) -> gpui::Div {
    let badge = div()
        .size(px(24.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme::mark())
        .child(label(number.to_string(), 13., FontWeight::BOLD, theme::text()));
    div().flex().gap(px(12.)).child(badge).child(label(text, 15., FontWeight::NORMAL, theme::text()).flex_1().min_w_0().pt(px(1.)))
}

#[derive(Default)]
pub struct State {
    pub(super) status: Status,
    editing: Option<Step>,
    installing: Option<f32>,
    install_error: Option<String>,
    saving_key: bool,
    key_error: Option<String>,
    id_error: bool,
    pub signing_in: bool,
    copied: bool,
    created: bool,
    begun: bool,
    free: bool,
    unsure: bool,
    account_error: Option<String>,
    /// Whether the app is looking for Spotify on this phone.
    looking: bool,
    pub(super) shown: Option<Step>,
}

/// What someone sees when they open the app.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Door {
    Welcome,
    Setup(Step),
    NeedsPremium,
    App,
}

impl State {
    #[cfg(test)]
    pub(super) fn begin(&mut self) {
        self.begun = true;
    }

    #[cfg(test)]
    pub(super) fn set_created(&mut self, created: bool) {
        self.created = created;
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
        s.created = s.client_id || self.setup.created;
        s.account = s.account || s.signed_in;
        s.connected = self.playback.logged_in == Some(true) || (s.signed_in && !self.prefs.connect_left);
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

    pub(super) fn door(&self) -> Door {
        let begun = self.setup.begun || self.setup.status.account || self.setup.status.client_id;
        match self.open_step() {
            None => Door::App,
            Some(_) if self.prefs.without_spotify => Door::App,
            Some(_) if self.setup.free => Door::NeedsPremium,
            Some(step) if begun => Door::Setup(step),
            Some(_) => Door::Welcome,
        }
    }

    /// Opens the tutorial, and the browser with it when nobody has signed in yet.
    pub(super) fn begin_spotify(&mut self) {
        self.setup.begun = true;
        self.setup.free = false;
        if self.prefs.without_spotify {
            self.prefs.without_spotify = false;
            self.prefs.save();
        }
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
        self.prefs.connect_left = self.playback.logged_in != Some(true);
        self.prefs.save();
        self.find_spotify();
    }

    /// On a phone the last step is done as soon as the Spotify app answers.
    pub(super) fn find_spotify(&mut self) {
        if crate::mobile() && !self.setup.looking && self.open_step() == Some(Step::Connect) {
            self.setup.looking = true;
            self.request(Request::FindSpotify);
        }
    }

    pub(super) fn spotify_found(&mut self, found: bool) {
        self.setup.looking = false;
        if found {
            self.connect_done();
        }
    }

    pub(super) fn connect_done(&mut self) {
        if self.prefs.connect_left {
            self.prefs.connect_left = false;
            self.prefs.save();
        }
    }

    pub(super) fn forget_everything(&mut self) {
        if self.prefs.start_with_windows {
            crate::system::set(false);
        }
        Prefs::default().save();
        crate::look::forget_picture();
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
        if !crate::MOBILE && matches!(self.door(), Door::Setup(_)) && !self.setup.status.player && self.setup.install_error.is_none() && !crate::web_api::offline() {
            self.install_player();
        }
        if !had_player && self.setup.status.player && self.playback.health == Health::NotInstalled {
            self.request(Request::RestartPlayer);
        }
    }

    pub fn card_action(&mut self, request: Request) {
        match request {
            Request::InstallPlayer => self.install_player(),
            Request::PairPlayer => {
                self.playback.pairing_ended = false;
                self.request(Request::PairPlayer);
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
        if self.setup.saving_key {
            return false;
        }
        let Some(key) = setup::parse_key(&key).map(str::to_owned) else {
            self.setup.key_error = Some(BAD_KEY.into());
            return false;
        };
        if !self.steps().player {
            self.setup.key_error = Some(NO_PLAYER.into());
            return false;
        }
        self.setup.saving_key = true;
        self.setup.key_error = None;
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
            }
            Msg::Forgotten(_) => self.setup.status = setup::status(),
            _ => {}
        }
    }
}

pub struct Inputs {
    client_id: Entity<TextInput>,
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
        (theme::accent(), theme::accent(), theme::on_accent())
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
        .hover(move |s| s.bg(over))
        .active(|s| s.opacity(0.85))
        .cursor_pointer()
        .child(label(text, 14., FontWeight::BOLD, fg))
}

fn boxed() -> gpui::Div {
    div().flex_1().min_w(px(FIELD_W)).min_h(px(40.)).px(px(12.)).py(px(8.)).flex().items_center().rounded(px(12.)).bg(theme::raised())
}

fn field(input: &Entity<TextInput>, min_w: f32, action: Stateful<gpui::Div>) -> gpui::Div {
    div().flex().flex_wrap().items_center().gap(px(8.)).child(boxed().min_w(px(min_w)).child(input.clone())).child(action)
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

fn title(step: Step) -> &'static str {
    match step {
        Step::Account => "Sign in with Spotify",
        Step::Create => "Make your Spotify app",
        Step::ClientId => "Copy your Client ID",
        Step::Key => "Add your player key",
        Step::SignIn => "Allow access",
        Step::Connect if crate::mobile() => "Connect Spotify",
        Step::Connect => "Connect the player",
    }
}

impl Shell {
    pub(super) fn forget_everything(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.edit_setup(cx, Model::forget_everything);
        self.settings_replaced(cx);
        self.lib_open = false;
        for input in [&self.search, &self.lib_search, &self.inputs.client_id, &self.inputs.key] {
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

    fn uri_row(&self, copied: bool, cx: &mut Context<Self>) -> gpui::Div {
        let copy = button("setup-copy-uri", if copied { "Copied" } else { "Copy" }, true).on_click(cx.listener(|this, _, _, cx| this.copy(REDIRECT_URI, cx)));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .pl(px(36.))
            .child(boxed().max_w(px(380.)).child(label(REDIRECT_URI, 14., FontWeight::MEDIUM, theme::text())))
            .child(copy)
    }

    fn id_field(&self, cx: &mut Context<Self>) -> gpui::Div {
        let wrong = self.model.read(cx).setup.id_error;
        let go = button("setup-client-id", "Continue", true).debug_selector(|| "setup-client-id".into()).on_click(cx.listener(|this, _, _, cx| this.submit_client_id(cx)));
        // A phone has no quick way to paste into a box.
        let paste = crate::mobile().then(|| {
            button("setup-paste", "Paste", false).debug_selector(|| "setup-paste".into()).on_click(cx.listener(|this, _, _, cx| {
                let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
                this.inputs.client_id.update(cx, |i, cx| i.set_text(copied.trim(), cx));
            }))
        });
        div().flex().flex_col().gap(px(8.)).child(field(&self.inputs.client_id, ID_FIELD_W, go).children(paste)).when(wrong, |d| d.child(error(BAD_ID)))
    }

    fn key_field(&self, cx: &mut Context<Self>) -> gpui::Div {
        let state = &self.model.read(cx).setup;
        let (saving, failed) = (state.saving_key, state.key_error.clone());
        let save = button("setup-key", if saving { "Saving…" } else { "Save" }, true).on_click(cx.listener(|this, _, _, cx| this.submit_key(cx)));
        div().flex().flex_col().gap(px(8.)).child(field(&self.inputs.key, FIELD_W, save)).children(failed.map(error))
    }

    fn player_download(&self, cx: &mut Context<Self>) -> gpui::Div {
        let m = self.model.read(cx);
        let (installed, failed) = (m.steps().player, m.setup.install_error.clone());
        let progress = m.setup.installing.map(|_| m.setup.install_label("Downloading"));
        let status = match (progress, installed) {
            (Some(progress), _) => Some(label(format!("{progress} of Spotify's player"), 14., FontWeight::BOLD, theme::text())),
            (None, true) => None,
            (None, false) => Some(
                div().child(button("setup-install", "Download the player again", false).on_click(cx.listener(|this, _, _, cx| this.edit_setup(cx, Model::install_player)))),
            ),
        };
        let terms = div()
            .flex()
            .flex_wrap()
            .gap_x(px(6.))
            .child(hint("Spotify's player downloads by itself. Using it means you accept"))
            .child(link("setup-terms", "Spotify's terms", setup::PLAYER_TERMS));
        div().flex().flex_col().gap(px(8.)).children(status).children(failed.map(error)).child(terms)
    }

    fn step_body(&mut self, step: Step, room: f32, cx: &mut Context<Self>) -> gpui::Div {
        let body = div().flex().flex_col().gap(px(14.));
        let dashboard = button("setup-dashboard", "Open Spotify dashboard", step == Step::Create).on_click(|_, _, cx| super::open_page(setup::DASHBOARD_URL, cx));
        match step {
            Step::Account => {
                let state = &self.model.read(cx).setup;
                let (waiting, unsure) = (state.signing_in, state.unsure);
                let failed = state.account_error.clone().or(self.model.read(cx).playback.auth_error.clone());
                if unsure {
                    let answer = |id: &'static str, text: &'static str, yes: bool, cx: &mut Context<Self>| {
                        button(id, text, yes).on_click(cx.listener(move |this, _, _, cx| this.edit_setup(cx, |m| {
                            (m.setup.unsure, m.setup.signing_in) = (false, true);
                            m.request(Request::HasPremium(yes));
                        })))
                    };
                    let answers = div().flex().gap(px(10.)).child(answer("setup-premium", "Yes", true, cx)).child(answer("setup-free", "No", false, cx));
                    return body.child(hint("Do you have Spotify Premium?")).child(answers);
                }
                let go = button("setup-account", if waiting { WAITING } else { "Sign in with Spotify" }, true)
                    .on_click(cx.listener(|this, _, _, cx| this.edit_setup(cx, Model::meet)));
                body.child(go).children(failed.map(error))
            }
            Step::Create => {
                let (copied, created) = (self.model.read(cx).setup.copied, self.model.read(cx).steps().created);
                let next = button("setup-created", "I clicked Save", true).on_click(cx.listener(|this, _, _, cx| this.edit_setup(cx, |m| m.setup.created = true)));
                body.child(dashboard)
                    .child(point(1, "Click Create app."))
                    .child(picture(&CREATE_BUTTON, room))
                    .child(point(2, "Type any name and description."))
                    .child(point(3, "Paste this address into Redirect URI and click Add."))
                    .child(self.uri_row(copied, cx))
                    .child(point(4, "Check that it shows above the box."))
                    .child(point(5, "Agree to the terms."))
                    .child(point(6, "Click Save."))
                    .child(picture(&CREATE_FORM, room))
                    .when(!created, |d| d.child(next))
            }
            Step::ClientId => body
                .child(point(1, "Copy the Client ID from your new app."))
                .child(picture(&CLIENT_ID, room))
                .child(point(2, "Paste it here."))
                .child(self.id_field(cx)),
            Step::Key => body
                .child(dashboard)
                .child(point(1, "Click Spotify Soloist API Key."))
                .child(picture(&KEY_BUTTON, room))
                .child(point(2, "Create a key if there is none, and copy it."))
                .child(picture(&PLAYER_KEY, room))
                .child(point(3, "Paste it here."))
                .child(self.key_field(cx))
                .child(self.player_download(cx)),
            Step::SignIn => {
                let waiting = self.model.read(cx).setup.signing_in;
                let failed = self.model.read(cx).playback.auth_error.clone();
                let go = button("setup-sign-in", if waiting { WAITING } else { "Allow" }, true)
                    .on_click(cx.listener(|this, _, _, cx| this.edit_setup(cx, Model::sign_in)));
                body.child(hint("Lets your new app show your library.")).child(go).children(failed.map(error))
            }
            Step::Connect if crate::mobile() => {
                let body = body.child(hint("The Spotify app plays the music here, so you don't need a player key."));
                if self.model.read(cx).setup.looking {
                    return body.child(hint("Looking for Spotify…"));
                }
                let skip = quiet_button("setup-skip", "Skip for now").on_click(cx.listener(|this, _, _, cx| this.edit_setup(cx, Model::connect_done)));
                body.child(point(1, "Open Spotify on this phone."))
                    .child(point(2, "Check that it has the same account."))
                    .child(point(3, "Come back here."))
                    .child(button("setup-spotify", "Open Spotify", true).debug_selector(|| "setup-spotify".into()).on_click(|_, _, _| super::open_spotify()))
                    .child(skip)
            }
            Step::Connect if !self.model.read(cx).playback.pairing_ended => body.child(hint("Connecting by itself…")),
            Step::Connect => {
                let skip = quiet_button("setup-skip", "Skip for now").on_click(cx.listener(|this, _, _, cx| this.edit_setup(cx, Model::connect_done)));
                body.child(hint("Open the normal Spotify app with the same account."))
                    .child(point(1, "Click the devices icon and pick Rusty Player."))
                    .child(point(2, "Rusty Player moves to the top, and you are done."))
                    .child(picture(&PICK_DEVICE, room))
                    .child(skip)
            }
        }
    }

    fn change_body(&self, step: Step, cx: &mut Context<Self>) -> gpui::Div {
        let (page, url, input) = match step {
            Step::Key => ("Open key page", setup::KEY_URL, self.key_field(cx)),
            _ => ("Open Spotify dashboard", setup::DASHBOARD_URL, self.id_field(cx)),
        };
        div().flex().flex_col().gap(px(12.)).child(button("setup-page", page, false).on_click(move |_, _, cx| super::open_page(url, cx))).child(input)
    }

    pub(super) fn setup_page(&mut self, open: Step, cx: &mut Context<Self>) -> AnyElement {
        let (editing, steps, shown) = {
            let m = self.model.read(cx);
            (m.setup.editing, m.steps(), m.setup.shown)
        };
        if shown != Some(open) {
            self.main_scroll.set_offset(Default::default());
            self.model.update(cx, |m, _| m.setup.shown = Some(open));
        }
        let at = Step::ALL.iter().position(|&s| s == open).unwrap_or(0);
        let room = self.main_w.min(PAGE_W) - PAGE_SIDES - 2. * CARD_PAD - INDENT;
        let cards: Vec<AnyElement> = Step::ALL
            .iter()
            .copied()
            .enumerate()
            .map(|(i, step)| {
                let current = step == open;
                let done = !current && (i < at || steps.done(step));
                let again = done && !matches!(step, Step::Account | Step::SignIn | Step::Connect);
                let reopened = again && editing == Some(step);
                let badge = div()
                    .size(px(28.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(if current { theme::accent() } else { theme::raised() });
                let badge = if done {
                    badge.child(icon("check", 16., theme::text()))
                } else {
                    let color = if current { theme::on_accent() } else { theme::text_2() };
                    badge.child(label((i + 1).to_string(), 13., FontWeight::BOLD, color))
                };
                let action = match step {
                    _ if reopened => "Close",
                    Step::ClientId | Step::Key => "Change",
                    _ => "Show",
                };
                let head = div()
                    .min_h(px(40.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(badge)
                    .child(label(title(step), 18., FontWeight::BOLD, if current || done { theme::text() } else { theme::text_2() }).flex_1())
                    .when(again, |d| {
                        d.child(button(("setup-change", i), action, false).self_center().on_click(cx.listener(move |this, _, _, cx| this.toggle_step(step, cx))))
                    });
                let body = (current || reopened)
                    .then(|| slide(self.step_body(step, room, cx).pt(px(12.)).pb(px(8.)).pl(px(INDENT)), ("setup-body", i), 0., -8.));
                div().flex().flex_col().px(px(CARD_PAD)).py(px(10.)).rounded(px(24.)).bg(theme::card()).child(head).children(body).into_any_element()
            })
            .collect();
        let without = quiet_button("setup-without", "Continue without Spotify").self_center().on_click(cx.listener(|this, _, _, cx| this.edit_setup(cx, Model::go_without_spotify)));
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .pb(px(8.))
            .child(label("Set up Spotify", 32., FontWeight::BOLD, theme::text()))
            .child(without);
        div()
            .debug_selector(|| "setup".into())
            .flex()
            .flex_col()
            .gap(px(8.))
            .w_full()
            .max_w(px(PAGE_W))
            .mx_auto()
            .px(px(PAGE_SIDES / 2.))
            .pt(px(super::room::top()))
            .pb(px(super::room::floor() + 20.))
            .child(head)
            .children(cards)
            .into_any_element()
    }

    pub(super) fn connection_row(&mut self, step: Step, name: &'static str, action: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let editing = self.model.read(cx).setup.editing == Some(step);
        let body = editing.then(|| slide(self.change_body(step, cx).pt(px(8.)).pb(px(8.)), ("settings-body", step as usize), 0., -8.));
        div()
            .flex()
            .flex_col()
            .child(
                super::settings::row(name)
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
        for shown in [CREATE_BUTTON, CREATE_FORM, CLIENT_ID, KEY_BUTTON, PLAYER_KEY, PICK_DEVICE] {
            let bytes = crate::assets::Assets.load(shown.path).unwrap().expect(shown.path);
            let side = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as f32;
            assert_eq!((side(16), side(20)), shown.size, "{}", shown.path);
        }
    }
}
