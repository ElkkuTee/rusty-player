//! The settings only a phone or tablet has: the screen, the music that is already there and the space the app takes.

use std::time::Duration;

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, prelude::*};

use super::settings::{group, row};
use super::shell::Shell;
use super::zoom::px;
use super::{Model, label, theme};
use crate::backend::Request;
use crate::nav::Route;
use crate::store::Prefs;
use crate::system::Storage;

const NOT_ALLOWED: &str = "Android didn't allow it. Turn on Music and audio for Rusty Player in the phone's settings";

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Space {
    #[default]
    Unknown,
    Asked,
    Known(Storage),
}

/// What the phone was asked for last.
#[derive(Clone, Copy, PartialEq)]
pub struct Told {
    lit: bool,
    full: bool,
    mix: bool,
    calm: bool,
}

fn size_text(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    match mb {
        ..0.05 => "0 MB".into(),
        ..10. => format!("{mb:.1} MB"),
        ..1000. => format!("{mb:.0} MB"),
        _ => format!("{:.1} GB", mb / 1000.),
    }
}

fn may_read_music() -> bool {
    #[cfg(target_os = "android")]
    return crate::android::may_read_music();
    #[cfg(not(target_os = "android"))]
    true
}

fn ask_for_music() {
    #[cfg(target_os = "android")]
    crate::android::ask_for_music();
}

impl Model {
    /// At the start and each time the app comes back, since songs come and go outside of it.
    pub(super) fn look_for_music(&mut self) {
        if crate::mobile() && self.prefs.find_music && !self.files.adding {
            self.request(Request::FindFiles { first: false });
        }
    }

    pub(super) fn set_find_music(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.find_music = on;
        self.prefs.save();
        if !on {
            self.remove_files(self.files.list.iter().filter(|s| s.found).map(|s| s.uri.clone()).collect());
        } else if may_read_music() {
            self.files.adding = true;
            self.request(Request::FindFiles { first: true });
        } else {
            ask_for_music();
            cx.spawn(async move |this, cx| {
                // Android's question covers the app. When it was refused twice before, no question comes.
                loop {
                    cx.background_executor().timer(Duration::from_millis(700)).await;
                    let Ok(back) = this.update(cx, |m, _| m.window_active) else { return };
                    if back {
                        break;
                    }
                }
                let _ = this.update(cx, |m, cx| {
                    if may_read_music() {
                        m.set_find_music(m.prefs.find_music, cx);
                    } else {
                        m.prefs.find_music = false;
                        m.prefs.save();
                        m.show_notice(NOT_ALLOWED.into(), cx);
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub(super) fn files_found(&mut self, new: usize, cx: &mut Context<Self>) {
        self.files.adding = false;
        let text = if new == 0 { "No new music was found on this phone".into() } else { format!("{} found", crate::files::count(new)) };
        self.show_notice(text, cx);
    }
}

impl Shell {
    pub(super) fn forget_told(&mut self, cx: &mut Context<Self>) {
        if let Some(Told { calm, .. }) = self.phone_told.take()
            && calm
        {
            cx.set_reduce_motion(false);
        }
    }

    /// Tells the phone what the settings about the screen and the sound ask for right now.
    pub(super) fn tell_phone(&mut self, phone: bool, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        let p = &m.prefs;
        let reading = *m.history.current() == Route::Lyrics || self.lyrics.full;
        let wanted = Told { lit: p.keep_lit && m.window_active && (reading || phone && m.side_open), full: p.full_screen, mix: p.mix_sound, calm: p.save_battery };
        let before = self.phone_told.replace(wanted);
        if before == Some(wanted) {
            return;
        }
        if wanted.calm != before.is_some_and(|b| b.calm) {
            cx.defer(move |cx| cx.set_reduce_motion(wanted.calm));
        }
        #[cfg(target_os = "android")]
        {
            crate::android::set_screen(wanted.lit, wanted.full);
            crate::android::mix_sound(wanted.mix);
        }
    }

    pub(super) fn device_groups(&mut self, p: &Prefs, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let screen = [
            self.switch_row("set-full", "Full screen", p.full_screen, |p| p.full_screen = !p.full_screen, cx),
            self.switch_row("set-lit", "Keep screen on in the player and lyrics", p.keep_lit, |p| p.keep_lit = !p.keep_lit, cx),
            self.switch_row("set-calm", "Battery saver", p.save_battery, |p| p.save_battery = !p.save_battery, cx),
        ];
        let on = p.find_music;
        let find = super::switch("set-find", on).debug_selector(|| "set-find".into()).on_click(cx.listener(move |this, _, _, cx| this.model.update(cx, |m, cx| m.set_find_music(!on, cx))));
        let files = [row("Find music on this phone").child(find).into_any_element()];
        vec![group("Screen", screen), group("Your files", files), self.storage_group(cx)]
    }

    fn storage_group(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let space = self.model.read(cx).space;
        if space == Space::Unknown {
            self.model.update(cx, |m, _| {
                m.space = Space::Asked;
                m.request(Request::MeasureStorage);
            });
        }
        let size = |of: fn(Storage) -> u64| {
            let text = if let Space::Known(s) = space { size_text(of(s)) } else { "…".into() };
            label(text, 14., gpui::FontWeight::NORMAL, theme::text_2()).flex_none()
        };
        let clear = super::setup::quiet_button("set-clear", "Clear").debug_selector(|| "set-clear".into()).self_center().on_click(cx.listener(|this, _, _, cx| {
            this.model.update(cx, |m, cx| {
                m.space = Space::Asked;
                m.request(Request::ClearSaved);
                cx.notify();
            })
        }));
        let saved = gpui::div().flex().flex_none().items_center().gap(px(12.)).child(size(|s| s.saved)).child(clear);
        group("Storage", [row("Added songs").child(size(|s| s.songs)).into_any_element(), row("Saved covers").child(saved).into_any_element()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short() {
        assert_eq!([0, 4_200_000, 48_000_000, 1_260_000_000].map(size_text), ["0 MB", "4.2 MB", "48 MB", "1.3 GB"]);
    }

    #[gpui::test]
    fn found_music_leaves_when_it_is_turned_off(cx: &mut gpui::TestAppContext) {
        let (tx, rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        model.update(cx, |m, cx| {
            m.set_find_music(true, cx);
            assert!(matches!(rx.try_recv(), Ok(Request::FindFiles { first: true })));
            let song = |uri: &str, found| crate::files::Song { uri: uri.into(), found, ..Default::default() };
            m.handle(crate::backend::Msg::Files(vec![song("file:mine", false), song("file:found", true)]), cx);
            m.handle(crate::backend::Msg::FilesFound(1), cx);
            assert_eq!(m.notice.as_deref(), Some("1 song found"));
            m.set_find_music(false, cx);
            assert_eq!(m.files.list.len(), 1);
            assert!(matches!(rx.try_recv(), Ok(Request::RemoveFiles(uris)) if uris == ["file:found"]));
        });
    }
}
