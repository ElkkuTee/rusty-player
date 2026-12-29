use gpui::{Context, FontWeight, KeyDownEvent, ParentElement, Styled, Window, div};

use super::shell::Shell;
use super::zoom::px;
use super::{label, theme};
use engine::keybinds::Act;


const LEFT: [(&str, &str); 14] = [
    ("Play or pause", "Space"),
    ("Next song", concat!(command!(), " + Right")),
    ("Previous song", concat!(command!(), " + Left")),
    ("Forward 5 seconds", "Shift + Right"),
    ("Back 5 seconds", "Shift + Left"),
    ("Volume up", concat!(command!(), " + Up")),
    ("Volume down", concat!(command!(), " + Down")),
    ("Mute", "M"),
    ("Shuffle", concat!(command!(), " + S")),
    ("Repeat", concat!(command!(), " + R")),
    ("Like the playing song", concat!(option!(), " + Shift + B")),
    ("Select songs", concat!(command!(), " + Click")),
    ("Select a range", "Shift + Click"),
    ("Select the whole list", concat!(command!(), " + A")),
];

const RIGHT: [(&str, &str); 15] = [
    ("Quick search", concat!(command!(), " + K")),
    ("Search page", concat!(command!(), " + L")),
    ("Find in this list", concat!(command!(), " + F")),
    ("Back", concat!(option!(), " + Left")),
    ("Forward", concat!(option!(), " + Right")),
    ("Home", concat!(option!(), " + Shift + H")),
    ("Liked Songs", concat!(option!(), " + Shift + S")),
    ("Next up", concat!(option!(), " + Shift + Q")),
    ("Right panel", concat!(option!(), " + Shift + R")),
    ("Mini player", concat!(option!(), " + Shift + O")),
    ("Library", concat!(option!(), " + Shift + L")),
    ("New playlist", concat!(command!(), " + N")),
    ("Settings", concat!(command!(), " + ,")),
    ("Equalizer", concat!(option!(), " + Shift + T")),
    ("Close what is open", "Esc"),
];

fn column(rows: &[(&'static str, &'static str)]) -> gpui::Div {
    div().flex_1().flex().flex_col().gap(px(10.)).children(rows.iter().map(|(what, keys)| {
        div()
            .flex()
            .justify_between()
            .gap(px(12.))
            .child(label(*what, 14., FontWeight::NORMAL, theme::text()))
            .child(super::keycap(*keys))
    }))
}

pub(super) fn list() -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(div().flex().gap(px(40.)).child(column(&LEFT)).child(column(&RIGHT)))
        .child(label("A right-click menu shows its own keys; they work while it is open.", 13., FontWeight::NORMAL, theme::text_2()))
}

impl Shell {
    pub(super) fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, mods) = (ev.keystroke.key.as_str(), ev.keystroke.modifiers);
        if self.binds.recording.is_some() {
            self.record(ev, cx);
            cx.stop_propagation();
            return;
        }
        if ev.is_held || self.dialog.is_some() {
            return;
        }
        let (command, other) = if cfg!(target_os = "macos") { (mods.platform, mods.control) } else { (mods.control, mods.platform) };
        let only = |ctrl: bool, shift: bool| command == ctrl && mods.shift == shift && !mods.alt && !other;
        let used = if only(false, false) {
            self.press_menu_key(key, window, cx) || key == "delete" && self.ask_remove(cx)
        } else if only(true, false) && key == "n" {
            self.new_playlist(cx)
        } else if only(true, false) && key == "a" {
            self.pick_everything(cx)
        } else if only(false, true) && matches!(key, "left" | "right") {
            self.act(if key == "left" { Act::Back } else { Act::Ahead }, cx);
            true
        } else if only(false, true) {
            self.press_menu_key(&format!("shift-{key}"), window, cx)
        } else {
            false
        };
        if used {
            cx.stop_propagation();
        }
    }

    fn new_playlist(&mut self, cx: &mut Context<Self>) -> bool {
        self.model.update(cx, |m, cx| {
            let ready = m.signed_in();
            if ready {
                m.create_playlist(Vec::new());
                cx.notify();
            }
            ready
        })
    }

    /// Back on a phone belongs to the app whatever has the focus. If it slipped past, Android would close the window.
    pub(super) fn take_back(cx: &mut Context<Self>) {
        let me = cx.weak_entity();
        cx.intercept_keystrokes(move |press, window, cx| {
            if press.keystroke.key == "escape" {
                cx.stop_propagation();
                me.update(cx, |this, cx| {
                    // While someone types it only puts the keyboard away.
                    if super::text_input::typing(window).is_some() {
                        window.focus(&this.focus, cx);
                        cx.notify();
                    } else {
                        this.dismiss(window, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    pub(super) fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.take().is_some() || self.menu.take().is_some() || self.confirm_row.take().is_some() {
        } else if self.bar.read(cx).open.is_some() {
            self.bar.update(cx, |bar, cx| {
                bar.open = None;
                cx.notify();
            });
        } else if self.quick.open {
            self.close_quick(window, cx);
        } else if self.lyrics.full {
            self.read_full_screen(false, window, cx);
        } else if self.model.read(cx).song_only {
            self.show_alone(false, false, window, cx);
        } else if self.moving_blocks {
            self.move_blocks(cx);
        } else if self.profile.open {
            self.profile.open = false;
        } else if self.drop_picks(cx) {
        } else if self.model.read(cx).add_open || self.model.read(cx).devices_open {
            self.model.update(cx, |m, cx| {
                m.add_open = false;
                m.close_devices();
                cx.notify();
            });
        } else if engine::mobile() && !self.go_back(cx) {
            #[cfg(target_os = "android")]
            crate::android::leave();
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }
}
