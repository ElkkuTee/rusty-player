//! The phone layout: pages fill the screen, with the small player and four buttons floating below.

use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*};

use super::player_bar::PlayerBar;
use super::room::{self, MINI_H, NAV_GAP, NAV_H};
use super::shell::Shell;
use super::touch::Hot as _;
use super::zoom::px;
use super::{Model, art, icon, label, theme};
use crate::nav::Route;
use crate::player::Repeat;
use crate::state::fmt_time;

const EDGE: f32 = 12.;
const PLAY: f32 = 64.;

impl Shell {
    fn nav(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let route = self.model.read(cx).history.current().clone();
        let library = self.lib_open;
        // Beside the small player both are equally high.
        let high = if room::now().side_by_side { MINI_H } else { NAV_H };
        let signed_in = self.model.read(cx).signed_in();
        let place = |id: &'static str, picture: &'static str, name: &'static str, on: bool| {
            let ink = if on { theme::accent() } else { theme::soft() };
            div()
                .id(id)
                .debug_selector(move || id.into())
                .relative()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(3.))
                .child(super::motion::over((id, 0usize), div().absolute().left_0().right_0().top(px(5.)).bottom(px(5.)), move |t| {
                    div().size_full().rounded(px(high / 2. - 5.)).bg(theme::haze().opacity(t)).into_any_element()
                }))
                .child(icon(picture, 22., ink))
                .child(label(name, 11., FontWeight::SEMIBOLD, ink))
        };
        theme::docked(div(), high / 2.)
            .debug_selector(|| "nav".into())
            .w_full()
            .h(px(high))
            .flex_none()
            .px(px(10.))
            .flex()
            .items_center()
            .child(place("nav-home", "home", "Home", route == Route::Home && !library).on_click(cx.listener(|this, _, _, cx| this.go(Route::Home, cx))))
            .child(place("nav-search", "search", "Search", matches!(route, Route::Search(_)) && !library).on_click(cx.listener(|this, _, window, cx| this.visit_search(window, cx))))
            .child(if signed_in {
                place("nav-library", "library", "Library", library).on_click(cx.listener(|this, _, _, cx| {
                    this.lib_open = true;
                    cx.notify();
                }))
            } else {
                place("nav-files", "music", "Your files", matches!(route, Route::Files(_)) && !library).on_click(cx.listener(|this, _, _, cx| this.open_files(cx)))
            })
            .child(place("nav-settings", "sliders", "Settings", route == Route::Settings && !library).on_click(cx.listener(|this, _, _, cx| this.go(Route::Settings, cx))))
            .into_any_element()
    }

    /// Everything on a phone: the page, or the full player over it.
    pub(super) fn phone_frame(&mut self, main: AnyElement, bare: bool, toast: Option<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let room = room::now();
        let (_, right, below, left) = room.covered;
        let (sheet, song) = {
            let m = self.model.read(cx);
            (m.side_open, m.front().is_some())
        };
        let screen = div().relative().size_full().flex().flex_col().pl(px(left)).pr(px(right));
        if sheet && !bare {
            let (side, bar) = (div().flex_1().min_w_0().min_h_0().child(self.side.clone()), div().flex_1().child(self.bar.clone()));
            let body = div().size_full().px(px(20.)).pt(px(room.top)).pb(px(below + EDGE)).flex().gap(px(16.));
            let body = if room.side_by_side { body.items_center().child(side.h_full()).child(bar) } else { body.flex_col().child(side).child(bar.flex_none()) };
            let page = div().debug_selector(|| "sheet".into()).size_full().bg(theme::panel()).child(body);
            return screen.child(super::menu::slide(page, "sheet-in", 0., 60.)).children(toast).into_any_element();
        }
        let nav = (!bare).then(|| self.nav(cx));
        let mini = (song && !bare).then(|| div().debug_selector(|| "player".into()).occlude().w_full().children(super::touch::steady()).child(self.bar.clone()));
        let dock = div().absolute().left(px(left + EDGE)).right(px(right + EDGE)).bottom(px(room.low + EDGE)).flex().gap(px(NAV_GAP));
        let dock = if room.side_by_side { dock } else { dock.flex_col() };
        screen.child(main).child(dock.children(mini.map(|m| m.flex_1())).children(nav.map(|n| div().flex_1().occlude().children(super::touch::steady()).child(n)))).children(toast).into_any_element()
    }

    /// What the back button closes, nearest first. False when nothing is left to close.
    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) -> bool {
        if self.model.read(cx).side_open {
            self.model.update(cx, |m, cx| {
                m.close_side();
                cx.notify();
            });
            return true;
        }
        if room::phone() && self.lib_open {
            self.lib_open = false;
            cx.notify();
            return true;
        }
        if self.model.read(cx).history.can_back() {
            self.step(false, cx);
            return true;
        }
        false
    }
}

impl PlayerBar {
    pub(super) fn phone(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.model.read(cx).side_open { self.controls(cx) } else { self.mini(cx) }
    }

    fn mini(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.model.read(cx).front().cloned() else { return div().into_any_element() };
        let (at, long) = (self.position(cx), self.model.read(cx).front_long());
        let cover = self.model.update(cx, |m, _| m.cover(item.cover("default")));
        let done = if long > 0. { (at / long).clamp(0., 1.) as f32 } else { 0. };
        let line = div().absolute().left(px(22.)).right(px(22.)).bottom_0().h(px(2.)).rounded_full().bg(theme::track()).child(div().h_full().w(gpui::relative(done)).rounded_full().bg(theme::accent()));
        theme::docked(div(), 22.)
            .id("mini")
            .relative()
            .child(super::motion::halo("mini", theme::haze(), 22.))
            .w_full()
            .h(px(MINI_H))
            .pl(px(8.))
            .pr(px(10.))
            .flex()
            .items_center()
            .gap(px(12.))
            .on_click(cx.listener(|this, _, _, cx| this.act(cx, |m| m.show_side(super::SideTab::Playing))))
            .child(art(cover, px(48.), px(14.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(label(item.name().to_owned(), 15., FontWeight::SEMIBOLD, theme::text()).truncate())
                    .child(label(item.artists(), 13., FontWeight::NORMAL, theme::text_2()).truncate()),
            )
            .child(self.play(cx).on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()))
            .child(Self::next_of(40., cx).debug_selector(|| "mini-next".into()).flex_none().on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()))
            .child(line)
            .into_any_element()
    }

    fn controls(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (p, on_lyrics, tab, devices, files) = {
            let m = self.model.read(cx);
            (m.playback.clone(), *m.history.current() == Route::Lyrics, m.side_tab, m.devices_open, m.plays_files())
        };
        let ink = |on: bool| if on { theme::accent() } else { theme::soft() };
        let big = |id: &'static str, picture: &'static str, size: f32, color: gpui::Rgba| Self::button_of(48., id, picture, size, color).debug_selector(|| format!("sheet-{id}")).flex_none();
        // Both rows have the same places, so that their buttons stand right below each other.
        let places = |buttons: [Option<AnyElement>; 5]| {
            let place = |(i, button): (usize, Option<AnyElement>)| div().w(px(if i == 2 { PLAY } else { 48. })).flex_none().flex().justify_center().children(button);
            div().flex().items_center().justify_between().children(buttons.into_iter().enumerate().map(place))
        };
        let time = |ms: f64| label(fmt_time(ms), 12., FontWeight::NORMAL, theme::soft());
        let times = div().flex().justify_between().child(time(self.position(cx))).child(time(p.duration_ms()));
        let play = {
            let playing = self.model.read(cx).heard().0;
            div()
                .id("play")
                .debug_selector(|| "sheet-play".into())
                .size(px(PLAY))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme::accent())
                .shadow(vec![theme::glow(theme::accent(), 0.25, 30.)])
                .touched(theme::accent_hi())
                .child(icon(if playing { "pause" } else { "play" }, 28., theme::on_accent()))
                .on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::toggle_play)))
        };
        let shuffle = big("shuffle", "shuffle", 20., ink(p.shuffle)).on_click(cx.listener(|this, _, _, cx| {
            this.act(cx, |m| {
                let c = m.playback.toggle_shuffle();
                m.send([c]);
            })
        }));
        let prev = big("prev", "prev", 26., theme::text()).on_click(cx.listener(|this, _, _, cx| this.act(cx, |m| m.skip_prev())));
        let next = big("next", "next", 26., theme::text()).on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::skip_next)));
        let repeat = big("repeat", if p.repeat == Repeat::Track { "repeat-one" } else { "repeat" }, 20., ink(p.repeat != Repeat::Off)).on_click(cx.listener(|this, _, _, cx| {
            this.act(cx, |m| {
                let commands = m.playback.cycle_repeat();
                m.send(commands);
            })
        }));
        let main = places([shuffle, prev, play, next, repeat].map(|b| Some(b.into_any_element())));
        let like = p.saved.zip(p.uri().map(str::to_owned)).filter(|_| p.signed_in == Some(true) && !files).map(|(saved, uri)| {
            big("like", if saved { "liked" } else { "like" }, 22., ink(saved)).on_click(cx.listener(move |this, _, _, cx| {
                let uri = uri.clone();
                this.act(cx, |m| m.set_saved(uri, !saved));
            }))
        });
        let lyrics = big("lyrics", "lyrics", 20., ink(on_lyrics)).on_click(cx.listener(|this, _, _, cx| {
            this.act(cx, |m| {
                m.close_side();
                if *m.history.current() != Route::Lyrics {
                    m.toggle_lyrics();
                }
            })
        }));
        let queue = big("bar-queue", "queue", 20., ink(tab == super::SideTab::Queue)).on_click(cx.listener(|this, _, _, cx| {
            this.act(cx, |m| m.side_tab = if m.side_tab == super::SideTab::Queue { super::SideTab::Playing } else { super::SideTab::Queue })
        }));
        let devices = (!files).then(|| big("devices", "devices", 20., ink(devices)).on_click(cx.listener(|this, e, _, cx| {
            this.model.update(cx, |m, cx| {
                if !m.just_dismissed(e) {
                    m.toggle_devices();
                    cx.notify();
                }
            })
        })));
        let sleep = self.sleep_button(false, cx);
        let (lyrics, queue, sleep) = (Some(lyrics.into_any_element()), Some(queue.into_any_element()), Some(sleep.into_any_element()));
        // Files have no likes and no other devices. The rest spreads out, still below the buttons above.
        let more = places(if files { [lyrics, None, queue, None, sleep] } else { [like.map(IntoElement::into_any_element), lyrics, queue, devices.map(IntoElement::into_any_element), sleep] });
        div().w_full().flex().flex_col().gap(px(14.)).child(div().flex().flex_col().gap(px(2.)).child(self.seek(cx)).child(times)).child(main).child(more).into_any_element()
    }
}
