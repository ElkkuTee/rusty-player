use std::sync::{LazyLock, Once};

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{AnyElement, Context, FontWeight, IntoElement, KeyDownEvent, ParentElement, Styled, Window, div, prelude::*};

use super::popup::Say;
use super::shell::Shell;
use super::zoom::px;
use super::{icon, label, theme};
use crate::keybinds::{self, Act};
use crate::player::Command;
use crate::store::Prefs;

const SEEK_MS: f64 = 5000.;
const VOLUME_STEP: i16 = 10;
const ROW_H: f32 = 52.;

static PRESSED: LazyLock<(async_channel::Sender<u32>, async_channel::Receiver<u32>)> = LazyLock::new(async_channel::unbounded);

#[derive(Default)]
pub(super) struct Binds {
    manager: Option<GlobalHotKeyManager>,
    live: Vec<(HotKey, Act)>,
    refused: Vec<Act>,
    pub(super) recording: Option<Act>,
    problem: Option<(Act, String)>,
}

fn listen() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        GlobalHotKeyEvent::set_event_handler(Some(|e: GlobalHotKeyEvent| {
            if e.state() == HotKeyState::Pressed {
                let _ = PRESSED.0.try_send(e.id());
            }
        }));
    });
}

impl Binds {
    pub(super) fn new(prefs: &Prefs, cx: &mut Context<Shell>) -> Self {
        if cfg!(test) {
            return Self::default();
        }
        listen();
        cx.spawn(async move |this, cx| {
            while let Ok(id) = PRESSED.1.recv().await {
                let heard = this.update(cx, |this, cx| {
                    if let Some((_, act)) = this.binds.live.iter().find(|(key, _)| key.id() == id) {
                        this.act(*act, cx);
                    }
                });
                if heard.is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut binds = Self { manager: GlobalHotKeyManager::new().ok(), ..Default::default() };
        binds.apply(prefs);
        binds
    }

    fn apply(&mut self, prefs: &Prefs) {
        let Some(manager) = &self.manager else { return };
        for (key, _) in self.live.drain(..) {
            let _ = manager.unregister(key);
        }
        self.refused.clear();
        if prefs.keybinds_off || self.recording.is_some() {
            return;
        }
        for act in Act::ALL {
            let Some(key) = prefs.keybind(act) else { continue };
            match manager.register(key) {
                Ok(()) => self.live.push((key, act)),
                Err(_) => self.refused.push(act),
            }
        }
    }

    fn trouble(&self, act: Act) -> Option<String> {
        let own = self.problem.as_ref().filter(|(a, _)| *a == act).map(|(_, why)| why.clone());
        own.or_else(|| self.refused.contains(&act).then(|| "Another app uses these keys".into()))
    }
}

impl Shell {
    pub(super) fn act(&mut self, act: Act, cx: &mut Context<Self>) {
        match act {
            Act::Overlay => return cx.defer(super::overlay::toggle),
            Act::Louder => return self.nudge_volume(VOLUME_STEP, cx),
            Act::Quieter => return self.nudge_volume(-VOLUME_STEP, cx),
            _ => {}
        }
        self.model.update(cx, |m, cx| {
            match act {
                Act::PlayPause => m.toggle_play(),
                Act::Next => m.skip_next(),
                Act::Prev => m.send([Command::SkipPrev]),
                Act::Ahead => m.seek_by(SEEK_MS),
                Act::Back => m.seek_by(-SEEK_MS),
                Act::Mute => {
                    let c = m.toggle_mute();
                    m.send([c]);
                    m.tell(Say::Volume);
                }
                Act::Like => {
                    if let Some(uri) = m.front().map(|i| i.uri.clone()) {
                        m.toggle_saved(uri.clone());
                        m.tell(Say::Liked(m.is_saved(&uri)));
                    }
                }
                Act::Overlay | Act::Louder | Act::Quieter => {}
            }
            cx.notify();
        });
    }

    pub(super) fn settings_replaced(&mut self, cx: &mut Context<Self>) {
        self.binds.apply(&self.model.read(cx).prefs);
        self.match_look(cx);
    }

    fn change_keybinds(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Prefs)) {
        self.model.update(cx, |m, cx| {
            change(&mut m.prefs);
            m.prefs.save();
            cx.notify();
        });
        self.binds.apply(&self.model.read(cx).prefs);
        cx.notify();
    }

    fn start_recording(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        self.binds.recording = Some(act);
        self.binds.problem = None;
        self.binds.apply(&self.model.read(cx).prefs);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn stop_recording(&mut self, cx: &mut Context<Self>) {
        self.binds.problem = None;
        if self.binds.recording.take().is_some() {
            self.binds.apply(&self.model.read(cx).prefs);
            cx.notify();
        }
    }

    pub(super) fn record(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(act) = self.binds.recording else { return };
        if ev.is_held {
            return;
        }
        let bare = !ev.keystroke.modifiers.modified();
        if ev.keystroke.key == "escape" && bare {
            self.stop_recording(cx);
            return;
        }
        let Some(key) = keybinds::pressed(&ev.keystroke) else {
            self.binds.problem = Some((act, "This key can't be used".into()));
            cx.notify();
            return;
        };
        self.take_keybind(act, key, keybinds::typed(key), cx);
    }

    fn take_keybind(&mut self, act: Act, key: HotKey, types: Option<char>, cx: &mut Context<Self>) {
        let taken = self.model.read(cx).prefs.keybind_owner(key, act).map(|other| format!("Used by {}", other.name()));
        if let Some(why) = keybinds::why_not(key, types).or(taken) {
            self.binds.problem = Some((act, why));
            cx.notify();
            return;
        }
        self.binds.recording = None;
        self.binds.problem = None;
        self.change_keybinds(cx, |p| p.set_keybind(act, Some(key)));
    }

    fn keybind_row(&self, act: Act, cx: &mut Context<Self>) -> AnyElement {
        let key = self.model.read(cx).prefs.keybind(act);
        let recording = self.binds.recording == Some(act);
        let button = div()
            .id(("keybind", act as usize))
            .min_w(px(132.))
            .h(px(36.))
            .px(px(10.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded(px(18.))
            .border_1()
            .border_color(if recording { theme::accent() } else { gpui::rgba(0) })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| this.start_recording(act, window, cx)));
        let button = match key.filter(|_| !recording) {
            Some(key) => button.hover(|s| s.bg(theme::haze())).children(keybinds::caps(key).into_iter().map(cap)),
            None if recording => button.bg(theme::accent().opacity(0.14)).child(label("Press your keys", 13., FontWeight::SEMIBOLD, theme::accent())),
            None => button.bg(theme::haze()).hover(|s| s.bg(theme::track())).child(label("Set keybind", 13., FontWeight::SEMIBOLD, theme::soft())),
        };
        let clear = div()
            .id(("keybind-clear", act as usize))
            .size(px(32.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .when(key.is_some() && !recording, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(theme::haze()))
                    .tooltip(super::tip("Remove this keybind"))
                    .child(icon("close", 14., theme::text_2()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.binds.problem = None;
                        this.change_keybinds(cx, |p| p.set_keybind(act, None));
                    }))
            });
        div()
            .h(px(ROW_H))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(14.))
            .rounded(px(16.))
            .when(recording, |d| d.bg(theme::accent().opacity(0.08)))
            .child(icon(act.icon(), 18., theme::text_2()))
            .child(label(act.name(), 15., FontWeight::MEDIUM, theme::text()).flex_1().min_w_0())
            .children(self.binds.trouble(act).map(|why| label(why, 13., FontWeight::MEDIUM, theme::danger_text())))
            .child(button)
            .child(clear)
            .into_any_element()
    }

    pub(super) fn keybinds_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let off = self.model.read(cx).prefs.keybinds_off;
        let switch = super::switch("keybinds-on", !off).on_click(cx.listener(|this, _, _, cx| {
            this.binds.recording = None;
            this.binds.problem = None;
            this.change_keybinds(cx, |p| p.keybinds_off = !p.keybinds_off);
        }));
        let rows: Vec<AnyElement> = Act::ALL.into_iter().map(|act| self.keybind_row(act, cx)).collect();
        super::settings::glass_card()
            .pt(px(20.))
            .px(px(12.))
            .pb(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(24.))
                    .px(px(12.))
                    .pb(px(14.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .min_w_0()
                            .child(label("Global keybinds", 20., FontWeight::BOLD, theme::text()))
                            .child(label("These work everywhere, even in a game or with the window closed to the tray.", 14., FontWeight::NORMAL, theme::soft())),
                    )
                    .child(switch),
            )
            .child(div().flex().flex_col().when(off, |d| d.opacity(0.45)).children(rows))
            .into_any_element()
    }
}

fn cap(text: String) -> AnyElement {
    div()
        .min_w(px(30.))
        .h(px(26.))
        .px(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(theme::key())
        .border_t_1()
        .border_color(theme::shine())
        .child(label(text, 13., FontWeight::SEMIBOLD, theme::text()))
        .into_any_element()
}
