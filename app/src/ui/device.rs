//! The settings only a phone or tablet has: the screen, the music that is already there and the space the app takes.

use std::time::Duration;

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, prelude::*};

use super::shell::Shell;
use super::zoom::px;
use super::{Model, label, theme};
use engine::backend::Request;
use engine::nav::Route;
use engine::store::Prefs;
use engine::system::Storage;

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
        if engine::mobile() && self.prefs.find_music && !self.files.adding {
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
        let text = if new == 0 { "No new music was found on this phone".into() } else { format!("{} found", engine::files::count(new)) };
        self.show_notice(text, cx);
    }
}

impl Shell {
    pub(super) fn forget_told(&mut self, cx: &mut Context<Self>) {
        self.phone_told = None;
        self.match_calm(cx);
    }

    /// Tells the phone what the settings about the screen ask for right now.
    pub(super) fn tell_phone(&mut self, phone: bool, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        let p = &m.prefs;
        let reading = *m.history.current() == Route::Lyrics || self.lyrics.full;
        let wanted = Told { lit: p.keep_lit && m.window_active && (reading || phone && m.side_open), full: p.full_screen };
        let before = self.phone_told.replace(wanted);
        if before == Some(wanted) {
            return;
        }
        #[cfg(target_os = "android")]
        {
            if before.is_none() {
                crate::android::watch_covered();
            }
            crate::android::set_screen(wanted.lit, wanted.full);
        }
    }

    pub(super) fn find_music_control(&mut self, p: &Prefs, cx: &mut Context<Self>) -> AnyElement {
        let on = p.find_music;
        super::switch("set-find", on).debug_selector(|| "set-find".into()).on_click(cx.listener(move |this, _, _, cx| this.model.update(cx, |m, cx| m.set_find_music(!on, cx)))).into_any_element()
    }

    /// Asks once how much room everything takes.
    fn space_text(&mut self, of: fn(Storage) -> u64, cx: &mut Context<Self>) -> gpui::Div {
        let space = self.model.read(cx).space;
        if space == Space::Unknown {
            self.model.update(cx, |m, _| {
                m.space = Space::Asked;
                m.request(Request::MeasureStorage);
            });
        }
        let text = if let Space::Known(s) = space { size_text(of(s)) } else { "…".into() };
        label(text, 14., gpui::FontWeight::MEDIUM, theme::soft()).flex_none()
    }

    pub(super) fn songs_size(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.space_text(|s| s.songs, cx).into_any_element()
    }

    pub(super) fn covers_control(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let size = self.space_text(|s| s.saved, cx);
        let clear = super::setup::quiet_button("set-clear", "Clear").debug_selector(|| "set-clear".into()).self_center().on_click(cx.listener(|this, _, _, cx| {
            this.model.update(cx, |m, cx| {
                m.space = Space::Asked;
                m.request(Request::ClearSaved);
                cx.notify();
            })
        }));
        gpui::div().flex().flex_none().items_center().gap(px(12.)).child(size).child(clear).into_any_element()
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
            let song = |uri: &str, found| engine::files::Song { uri: uri.into(), found, ..Default::default() };
            m.handle(engine::backend::Msg::Files(vec![song("file:mine", false), song("file:found", true)]), cx);
            m.handle(engine::backend::Msg::FilesFound(1), cx);
            assert_eq!(m.notice.as_deref(), Some("1 song found"));
            m.set_find_music(false, cx);
            assert_eq!(m.files.list.len(), 1);
            assert!(matches!(rx.try_recv(), Ok(Request::RemoveFiles(uris)) if uris == ["file:found"]));
        });
    }
}
