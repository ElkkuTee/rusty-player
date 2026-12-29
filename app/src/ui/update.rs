use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

use super::shell::Shell;
use super::zoom::px;
use super::{Model, icon, label, theme, tip};
use engine::backend::{Msg, Request};
use engine::update::Found;

const NOW: &str = env!("CARGO_PKG_VERSION");
#[derive(Default)]
pub(super) enum State {
    #[default]
    Unknown,
    Checking,
    Newest,
    Unreachable,
    Found(Found),
    Getting { found: Found, done: f32, restart: bool },
    Ready(String),
}

fn percent(done: f32) -> SharedString {
    format!("{}%", (done * 100.) as u32).into()
}

impl Model {
    fn check_update(&mut self) {
        self.update = State::Checking;
        self.request(Request::CheckUpdate);
    }

    pub(super) fn get_update(&mut self, restart: bool) {
        if let State::Found(found) = &self.update {
            let found = found.clone();
            self.request(Request::GetUpdate(found.clone()));
            self.update = State::Getting { found, done: 0., restart };
        }
    }

    fn use_update(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "android")]
        if let Err(e) = crate::android::install_update() {
            self.show_notice(format!("Android did not take the update: {e}"), cx);
        }
        #[cfg(not(target_os = "android"))]
        cx.restart();
    }

    fn press_update(&mut self, cx: &mut Context<Self>) {
        match &mut self.update {
            State::Unknown | State::Newest | State::Unreachable => self.check_update(),
            State::Found(_) => self.get_update(true),
            State::Getting { restart, .. } => *restart = true,
            State::Ready(_) => self.use_update(cx),
            State::Checking => {}
        }
        cx.notify();
    }

    pub(super) fn update_message(&mut self, msg: Msg, cx: &mut Context<Self>) {
        let busy = matches!(self.update, State::Getting { .. } | State::Ready(_));
        match msg {
            Msg::UpdateChecked(answer) if !busy => {
                self.update = match answer {
                    Ok(Some(found)) => State::Found(found),
                    Ok(None) => State::Newest,
                    Err(_) => State::Unreachable,
                };
                if self.prefs.auto_update {
                    self.get_update(false);
                }
            }
            Msg::UpdateProgress(now) => {
                if let State::Getting { done, .. } = &mut self.update {
                    *done = now;
                }
            }
            Msg::UpdateInstalled(res) => {
                let State::Getting { found, restart, .. } = std::mem::take(&mut self.update) else { return };
                match res {
                    Ok(()) => {
                        self.update = State::Ready(found.version);
                        if restart {
                            self.use_update(cx);
                        }
                    }
                    Err(why) => {
                        self.update = State::Found(found);
                        if restart {
                            self.show_notice(why, cx);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

impl Shell {
    pub(super) fn update_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (face, hint) = match &self.model.read(cx).update {
            State::Found(found) => (icon("download", 18., theme::on_accent()).into_any_element(), format!("Update to {}. The app restarts", found.version)),
            State::Getting { found, done, .. } => (label(percent(*done), 13., FontWeight::BOLD, theme::on_accent()).into_any_element(), format!("Downloading {}", found.version)),
            State::Ready(version) => (icon("restart", 18., theme::on_accent()).into_any_element(), format!("Restart to use {version}")),
            _ => return None,
        };
        let button = div()
            .id("top-update")
            .debug_selector(|| "top-update".into())
            .h(px(36.))
            .min_w(px(36.))
            .px(px(9.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .rounded_full()
            .cursor_pointer()
            .bg(theme::accent())
            .child(face)
            .tooltip(tip(hint))
            .on_click(cx.listener(|this, _, _, cx| this.model.update(cx, Model::press_update)));
        Some(button)
    }

    /// What is known about a newer version, with a button for the next step.
    pub(super) fn update_control(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (state, action): (SharedString, Option<SharedString>) = match &self.model.read(cx).update {
            State::Unknown => (NOW.into(), Some("Check now".into())),
            State::Checking => ("Checking…".into(), None),
            State::Newest => (format!("{NOW} is the newest").into(), Some("Check again".into())),
            State::Unreachable => ("Could not reach GitHub".into(), Some("Try again".into())),
            State::Found(found) => (format!("{} is out", found.version).into(), Some("Update now".into())),
            State::Getting { found, done, .. } => (format!("Downloading {}", found.version).into(), Some(percent(*done))),
            State::Ready(version) => (format!("{version} is ready").into(), Some(if engine::MOBILE { "Install" } else { "Restart now" }.into())),
        };
        let action = action.map(|text| {
            super::setup::quiet_button("set-update", text)
                .debug_selector(|| "set-update".into())
                .self_center()
                .on_click(cx.listener(|this, _, _, cx| this.model.update(cx, Model::press_update)))
        });
        let state = label(state, 14., FontWeight::MEDIUM, theme::soft()).min_w_0().text_right();
        div().flex().items_center().justify_end().min_w_0().gap(px(14.)).child(state).children(action).into_any_element()
    }
}
