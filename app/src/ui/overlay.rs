use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnimationExt, App, Bounds, Context, DispatchPhase, Entity, FontWeight, IntoElement, MouseButton, MouseMoveEvent, ParentElement, Pixels, Point, Render, Size, SpringAnimation, Styled, Task, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, canvas, div, point, prelude::*, relative, size,
};

use super::player_bar::{PlayerBar, title_size};
use super::stage::Stage;
use super::zoom::px;
use super::{Model, art, label, theme};
use crate::look::{Mini, MiniStyle};

pub(super) use native::Grab;

const CARD_W: f32 = 232.;
const SLIM_COVER: f32 = 32.;
const SLIM_NAMES: f32 = 154.;
const SQUARE: f32 = 176.;
const CORNER: f32 = 16.;
const COVER: f32 = 44.;
const PAD: f32 = 8.;
const GAP: f32 = 10.;
const CONTROLS_H: f32 = 40.;
const LINE_H: f32 = 9.;
pub(super) const BUTTON: f32 = 32.;
pub(super) const GLOW: f32 = 3.;
const FOLD_AFTER: Duration = Duration::from_millis(350);
const EDGE: f32 = 24.;
const SETTLED: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, PartialEq, Debug)]
struct Shape {
    small: f32,
    full: f32,
    high: f32,
    grows: bool,
}

impl Shape {
    fn of(mini: &Mini) -> Self {
        let like = if mini.like { 34. } else { 0. };
        let volume = if mini.volume { 96. } else { 0. };
        match mini.style {
            MiniStyle::Card => Self { small: CARD_W, full: 316. + like, high: 2. * PAD + COVER + CONTROLS_H, grows: true },
            MiniStyle::Slim => Self { small: 216., full: 356. + like + volume, high: 2. * PAD + SLIM_COVER, grows: false },
            MiniStyle::Cover => Self { small: SQUARE, full: SQUARE, high: SQUARE, grows: false },
        }
    }

    fn window(self) -> Size<Pixels> {
        size(px(self.full), px(self.high))
    }
}

#[derive(Default)]
pub struct Fold {
    open: bool,
    left: Option<Instant>,
    shown: Rc<Cell<Option<Bounds<Pixels>>>>,
}

pub struct Overlay {
    bar: Entity<PlayerBar>,
    placing: Option<Task<()>>,
}

pub fn is_all_that_is_open(cx: &App) -> bool {
    cx.windows().iter().all(|w| w.downcast::<Overlay>().is_some() || w.downcast::<super::popup::Popup>().is_some())
}

pub(super) fn window_of<V: Render>(cx: &App) -> Option<WindowHandle<V>> {
    cx.windows().iter().find_map(|w| w.downcast())
}

pub fn toggle(cx: &mut App) {
    if let Some(stage) = window_of::<Stage>(cx) {
        let _ = stage.update(cx, |stage, _, cx| stage.shell.read(cx).model.clone().update(cx, switch));
    }
}

fn switch(m: &mut Model, cx: &mut Context<Model>) {
    m.prefs.overlay = !m.prefs.overlay;
    m.prefs.save();
    cx.notify();
}

pub(super) fn show_app(cx: &mut App) {
    crate::tray::show();
    if let Some(stage) = window_of::<Stage>(cx) {
        let _ = stage.update(cx, |_, window, _| window.activate_window());
    }
    cx.activate(true);
}

pub(super) fn follow(model: &Entity<Model>, cx: &mut App) {
    cx.observe(model, match_switch).detach();
    let model = model.clone();
    cx.defer(move |cx| match_switch(model, cx));
}

fn match_switch(model: Entity<Model>, cx: &mut App) {
    if crate::mobile() {
        return;
    }
    let (wanted, shown) = (model.read(cx).prefs.overlay, model.read(cx).overlay_shown);
    if wanted && !shown {
        model.update(cx, |m, _| m.overlay_shown = true);
        let opening = open(&model, cx);
        cx.spawn(async move |cx| {
            let failed = opening.await.is_err();
            model.update(cx, |m, cx| {
                if failed {
                    (m.prefs.overlay, m.overlay_shown) = (false, false);
                }
                cx.notify();
            });
        })
        .detach();
    } else if shown && !wanted && let Some(window) = window_of::<Overlay>(cx) {
        model.update(cx, |m, _| m.overlay_shown = false);
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }
}

fn place(saved: Option<(f32, f32)>, size: Size<Pixels>, screens: &[Bounds<Pixels>], main: Bounds<Pixels>) -> Bounds<Pixels> {
    let at = |origin| Bounds { origin, size };
    saved
        .map(|(x, y)| at(point(gpui::px(x), gpui::px(y))))
        .filter(|b| screens.iter().any(|s| s.contains(&b.center())))
        .unwrap_or_else(|| at(point(main.right() - size.width - gpui::px(EDGE), main.top() + gpui::px(EDGE))))
}

fn open(model: &Entity<Model>, cx: &mut App) -> Task<gpui::Result<WindowHandle<Overlay>>> {
    let displays = cx.displays();
    let screens: Vec<_> = displays.iter().map(|d| d.bounds()).collect();
    let main = cx.primary_display().map(|d| d.visible_bounds()).unwrap_or_default();
    let mini = &model.read(cx).prefs.mini;
    let full = super::zoom::within(mini.size(), || Shape::of(mini).window());
    let bounds = place(model.read(cx).prefs.overlay_at, full, &screens, main);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        display_id: displays.iter().find(|d| d.bounds().contains(&bounds.center())).map(|d| d.id()),
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let model = model.clone();
    cx.open_window(options, move |window, cx| {
        native::float(window, bounds, cx);
        cx.new(|cx| {
            cx.observe_window_bounds(window, Overlay::moved).detach();
            Overlay { bar: cx.new(|cx| PlayerBar::new(model, cx).into_overlay()), placing: None }
        })
    })
}

impl Overlay {
    fn moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Point { x, y } = window.bounds().origin;
        let model = self.bar.read(cx).model.clone();
        self.placing = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(SETTLED).await;
            model.update(cx, |m, _| {
                m.prefs.overlay_at = Some((x.into(), y.into()));
                m.prefs.save();
            });
        }));
    }
}

impl Render for Overlay {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let by = self.bar.read(cx).model.read(cx).prefs.mini.size();
        super::zoom::scaled(by, div().size_full().flex().items_start().child(self.bar.clone()))
    }
}

fn follow_mouse(grab: Rc<Cell<Option<Grab>>>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                if e.pressed_button != Some(MouseButton::Left) {
                    grab.set(None);
                } else if let Some(held) = grab.get() {
                    native::drag(window, held, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

fn fit_window(open: bool, shape: Shape, keep: (bool, bool), shown: Rc<Cell<Option<Bounds<Pixels>>>>) -> impl IntoElement {
    canvas(
        move |card, window, cx| {
            let near = |a: Pixels, b: Pixels| (a - b).abs() < gpui::px(1.);
            let folds = shape.small < shape.full;
            let part = (!open && folds && near(card.size.width, px(shape.small))).then_some(card);
            if (open || !folds || part.is_some()) && shown.replace(part) != part {
                native::show_only(window, part, cx);
            }
            let (room, mut full) = (window.viewport_size(), shape.window());
            if shape.grows {
                full.height = if open { card.size.height } else { room.height.max(full.height) };
            }
            if !near(room.width, full.width) || !near(room.height, full.height) {
                window.defer(cx, move |window, cx| native::resize(window, full, keep, cx));
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn spring(open: bool) -> SpringAnimation<Pixels> {
    SpringAnimation::new(super::library::PANEL_SPRING).to(gpui::px(if open { 100. } else { 0. }))
}

fn between(t: Pixels, small: f32, full: f32) -> Pixels {
    px(small + (full - small) * (f32::from(t) / 100.))
}

fn seen(t: Pixels) -> f32 {
    (f32::from(t) / 100.).clamp(0., 1.)
}

fn small(button: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    button.size(px(BUTTON)).flex_none().rounded(px(10.)).occlude()
}

fn time_line(done: f32, high: f32) -> gpui::Div {
    let round = high / 2.;
    div().w_full().h(px(high)).rounded(px(round)).bg(theme::track()).child(div().h_full().w(relative(done)).rounded(px(round)).bg(theme::text()))
}

fn opens_app(part: gpui::Div) -> gpui::Stateful<gpui::Div> {
    part.id("overlay-cover").occlude().cursor_pointer().on_click(|_, _, cx| cx.defer(show_app))
}

struct Face {
    mini: Mini,
    open: bool,
    item: Option<crate::player::Entity>,
    done: f32,
}

impl Face {
    fn names(&self, wide: f32) -> gpui::Div {
        let names = div().w(px(wide)).flex_none().flex().flex_col().line_height(relative(1.2));
        let short = self.mini.style != MiniStyle::Card;
        match &self.item {
            Some(i) => names
                .child(label(i.name().to_owned(), if short { 13. } else { title_size(i.name()) - 3. }, FontWeight::BOLD, theme::text()).when(short, |d| d.truncate()))
                .child(label(i.artists(), 11., FontWeight::NORMAL, theme::text_2()).when(short, |d| d.truncate())),
            None => names.child(label("Nothing playing", 13., FontWeight::SEMIBOLD, theme::text_2())),
        }
    }
}

impl PlayerBar {
    fn unfold(&mut self, stay: bool, window: &Window, cx: &mut Context<Self>) -> bool {
        if stay || cfg!(target_os = "macos") || window.is_window_hovered() || self.grab.get().is_some() || self.held.is_some() {
            (self.fold.open, self.fold.left) = (true, None);
        } else if self.fold.open {
            match self.fold.left {
                Some(left) => self.fold.open = left.elapsed() < FOLD_AFTER,
                None => {
                    self.fold.left = Some(Instant::now());
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(FOLD_AFTER).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                }
            }
        }
        self.fold.open
    }

    fn mini_like(&self, face: &Face, cx: &mut Context<Self>) -> Option<gpui::Stateful<gpui::Div>> {
        let uri = face.item.as_ref().filter(|_| face.mini.like)?.uri.clone();
        let saved = self.model.read(cx).is_saved(&uri);
        let (name, ink) = if saved { ("heart-fill", theme::accent()) } else { ("heart", theme::text_2()) };
        Some(small(Self::button("overlay-like", name, 16., ink)).on_click(cx.listener(move |this, _, _, cx| this.act(cx, |m| m.toggle_saved(uri.clone())))))
    }

    fn mini_volume(&self, face: &Face, wide: Option<f32>, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let line = self.volume(cx).occlude();
        let line = match wide {
            Some(w) => line.w(px(w)),
            None => line.flex_1(),
        };
        face.mini.volume.then(|| div().h(px(32.)).flex().items_center().gap(px(2.)).child(small(self.mute(cx))).child(line))
    }

    fn mini_buttons(&self, cx: &mut Context<Self>) -> [gpui::Stateful<gpui::Div>; 3] {
        [small(Self::prev(cx)), small(self.play(cx)), small(Self::next(cx))]
    }

    fn mini_card(&self, face: &Face, cover: gpui::AnyElement, cx: &mut Context<Self>) -> [gpui::AnyElement; 2] {
        let open = face.open;
        let names = face.names(CARD_W - 2. * PAD - COVER - GAP - 4.).when(face.mini.time && face.item.is_some(), |d| {
            let line = div().flex().items_end().overflow_hidden().child(time_line(face.done, 3.));
            d.child(line.with_spring("overlay-line", spring(open), move |el, t| el.h(between(t, LINE_H, 0.)).opacity(1. - seen(t))))
        });
        let seek = div().flex_1().h(px(32.)).mx(px(8.)).flex().items_center().when(face.mini.time, |d| d.child(self.seek(cx).debug_selector(|| "mini-seek".into()).flex_1().occlude()));
        let controls = div()
            .overflow_hidden()
            .flex()
            .items_end()
            .gap(px(2.))
            .children(self.mini_buttons(cx))
            .children(self.mini_like(face, cx))
            .child(seek)
            .children(self.mini_volume(face, Some(52.), cx).map(|d| d.debug_selector(|| "mini-end".into()).mr(px(6.))))
            .with_spring("overlay-controls", spring(open), move |el, t| el.h(between(t, 0., CONTROLS_H)).opacity(seen(t)));
        let song = div().min_h(px(COVER)).flex().items_center().gap(px(GAP)).child(opens_app(div()).child(cover)).child(names);
        [song.into_any_element(), controls.into_any_element()]
    }

    fn mini_slim(&self, face: &Face, cover: gpui::AnyElement, close: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> [gpui::AnyElement; 2] {
        let controls = div()
            .debug_selector(|| "mini-end".into())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .children(self.mini_buttons(cx))
            .children(self.mini_like(face, cx))
            .children(self.mini_volume(face, Some(52.), cx).map(|d| d.mr(px(8.))))
            .child(close)
            .with_spring("overlay-controls", spring(face.open), |el, t| el.opacity(seen(t)));
        let row = div().h(px(SLIM_COVER)).flex().items_center().gap(px(GAP)).child(opens_app(div()).child(cover)).child(face.names(SLIM_NAMES)).child(controls);
        let line = div().absolute().left(px(24.)).right(px(24.)).bottom(px(2.)).when(face.mini.time && face.item.is_some(), |d| d.child(time_line(face.done, 2.)));
        [row.into_any_element(), line.into_any_element()]
    }

    fn mini_cover(&self, face: &Face, cover: gpui::AnyElement, close: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> [gpui::AnyElement; 2] {
        let open = face.open;
        let line = div()
            .absolute()
            .left(px(10.))
            .right(px(10.))
            .bottom(px(9.))
            .when(face.mini.time && face.item.is_some(), |d| d.child(time_line(face.done, 3.)))
            .with_spring("overlay-line", spring(open), |el, t| el.opacity(1. - seen(t)));
        let top = div().flex().items_start().justify_between().child(opens_app(div()).child(face.names(SQUARE - 2. * PAD - 40.).pl(px(4.)).pt(px(4.)))).child(close);
        let middle = div().flex().justify_center().gap(px(6.)).children(self.mini_buttons(cx));
        let low = div()
            .debug_selector(|| "mini-end".into())
            .flex()
            .flex_col()
            .child(div().flex().items_center().justify_center().gap(px(2.)).children(self.mini_like(face, cx)).children(self.mini_volume(face, None, cx).map(|d| d.flex_1().pr(px(8.)))))
            .when(face.mini.time, |d| d.child(div().px(px(6.)).flex().child(self.seek(cx).debug_selector(|| "mini-seek".into()).flex_1().occlude())));
        let shade = div()
            .absolute()
            .inset_0()
            .p(px(PAD))
            .flex()
            .flex_col()
            .justify_between()
            .rounded(px(CORNER))
            .bg(theme::bar().opacity(0.88))
            .child(top)
            .child(middle)
            .child(low)
            .with_spring("overlay-controls", spring(open), |el, t| el.opacity(seen(t)));
        [div().relative().child(div().opacity(face.mini.solid()).child(cover)).child(line).into_any_element(), shade.into_any_element()]
    }

    pub(super) fn overlay(&mut self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let mini = self.model.read(cx).prefs.mini.clone();
        let (style, shape, solid) = (mini.style, Shape::of(&mini), mini.solid());
        let open = self.unfold(mini.stay_open, window, cx);
        let screen = window.display(cx).map(|d| d.bounds()).unwrap_or_default();
        let middle = window.bounds().center();
        let (right, low) = (middle.x > screen.center().x, middle.y > screen.center().y);

        let (item, position) = (self.model.read(cx).front().cloned(), self.position(cx));
        let done = item.as_ref().map_or(0., |i| (position / i.duration_ms().max(1.)) as f32).clamp(0., 1.);
        let (kind, side, round) = match style {
            MiniStyle::Card => ("default", COVER, 9.),
            MiniStyle::Slim => ("default", SLIM_COVER, SLIM_COVER / 2.),
            MiniStyle::Cover => ("large", SQUARE, CORNER),
        };
        let cover = self.model.update(cx, |m, _| m.cover(item.as_ref().and_then(|i| i.cover(kind))));
        let cover = art(cover, px(side), px(round)).into_any_element();
        let face = Face { mini, open, item, done };
        let close = small(Self::button("overlay-close", "close", 14., theme::text_3())).on_click(cx.listener(|this, _, _, cx| this.model.update(cx, switch)));
        let (parts, corner) = match style {
            MiniStyle::Card => {
                let close = close.absolute().top(px(PAD)).right(px(PAD)).with_spring("overlay-close-in", spring(open), |el, t| el.opacity(seen(t)));
                (self.mini_card(&face, cover, cx), Some(close))
            }
            MiniStyle::Slim => (self.mini_slim(&face, cover, close, cx), None),
            MiniStyle::Cover => (self.mini_cover(&face, cover, close, cx), None),
        };
        let square = style == MiniStyle::Cover;
        let card = div()
            .id("overlay")
            .debug_selector(|| "mini".into())
            .relative()
            .flex_none()
            .overflow_hidden()
            .when(!square, |d| d.p(px(PAD)).bg(theme::bar().opacity(solid)))
            .flex()
            .flex_col()
            .rounded(px(if style == MiniStyle::Slim { shape.high / 2. } else { CORNER }))
            .text_color(theme::text())
            .font_family(theme::font())
            .on_mouse_down(MouseButton::Left, {
                let grab = self.grab.clone();
                move |_, window, _| grab.set(native::grab(window))
            })
            .child(follow_mouse(self.grab.clone()))
            .child(fit_window(open, shape, (right, low), self.fold.shown.clone()))
            .children(parts)
            .when_some(corner.filter(|_| open), |d, close| d.child(close))
            .with_spring("overlay-card", spring(open), move |el, t| el.w(between(t, shape.small, shape.full)));
        div().size_full().flex().when(right, |d| d.justify_end()).when(!low, |d| d.items_start()).when(low, |d| d.items_end()).child(card).into_any_element()
    }
}

#[cfg(target_os = "windows")]
pub(super) mod native {
    use gpui::{App, Bounds, Pixels, Size, Window};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GetCursorPos, GetWindowLongPtrW, GetWindowRect, MA_NOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
        SetWindowLongPtrW, SetWindowPos, WM_MOUSEACTIVATE, WS_CAPTION, WS_EX_NOACTIVATE, WS_POPUP,
    };

    pub type Grab = (i32, i32);

    unsafe extern "system" fn answer(h: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        if msg == WM_MOUSEACTIVATE { MA_NOACTIVATE as LRESULT } else { unsafe { DefSubclassProc(h, msg, w, l) } }
    }

    fn scaled(window: &Window, v: Pixels) -> i32 {
        (f32::from(v) * window.scale_factor()).round() as i32
    }

    pub fn float(window: &Window, at: Bounds<Pixels>, cx: &App) {
        let Some(h) = crate::tray::hwnd(window) else { return };
        unsafe {
            SetWindowLongPtrW(h as _, GWL_EXSTYLE, GetWindowLongPtrW(h as _, GWL_EXSTYLE) | WS_EX_NOACTIVATE as isize);
            SetWindowLongPtrW(h as _, GWL_STYLE, WS_POPUP as isize | GetWindowLongPtrW(h as _, GWL_STYLE) & !(WS_CAPTION as isize));
            SetWindowSubclass(h as _, Some(answer), 1, 0);
        }
        let [x, y, w, tall] = [at.origin.x, at.origin.y, at.size.width, at.size.height].map(|v| scaled(window, v));
        put(h, (x, y, w, tall), SWP_FRAMECHANGED, cx);
    }

    fn cursor_and_corner(h: isize) -> (POINT, RECT) {
        let (mut at, mut outer) = (POINT::default(), RECT::default());
        unsafe {
            GetCursorPos(&mut at);
            GetWindowRect(h as _, &mut outer);
        }
        (at, outer)
    }

    fn put(h: isize, (x, y, w, tall): (i32, i32, i32, i32), part: u32, cx: &App) {
        cx.foreground_executor()
            .spawn(async move {
                unsafe { SetWindowPos(h as _, std::ptr::null_mut(), x, y, w, tall, part | SWP_NOZORDER | SWP_NOACTIVATE) };
            })
            .detach();
    }

    pub fn grab(window: &Window) -> Option<Grab> {
        let (at, outer) = cursor_and_corner(crate::tray::hwnd(window)?);
        Some((at.x - outer.left, at.y - outer.top))
    }

    pub fn drag(window: &Window, (x, y): Grab, cx: &App) {
        let Some(h) = crate::tray::hwnd(window) else { return };
        let at = cursor_and_corner(h).0;
        put(h, (at.x - x, at.y - y, 0, 0), SWP_NOSIZE, cx);
    }

    pub fn show_only(window: &Window, part: Option<Bounds<Pixels>>, cx: &App) {
        let Some(h) = crate::tray::hwnd(window) else { return };
        let part = part.map(|b| [b.left(), b.top(), b.right(), b.bottom()].map(|v| scaled(window, v)));
        cx.foreground_executor()
            .spawn(async move {
                unsafe { SetWindowRgn(h as _, part.map_or(std::ptr::null_mut(), |[left, top, right, bottom]| CreateRectRgn(left, top, right, bottom)), 1) };
            })
            .detach();
    }

    pub fn resize(window: &mut Window, size: Size<Pixels>, (right, low): (bool, bool), cx: &App) {
        let Some(h) = crate::tray::hwnd(window) else { return };
        let (outer, w, tall) = (cursor_and_corner(h).1, scaled(window, size.width), scaled(window, size.height));
        let x = if right { outer.right - w } else { outer.left };
        let y = if low { outer.bottom - tall } else { outer.top };
        put(h, (x, y, w, tall), 0, cx);
    }
}

#[cfg(not(target_os = "windows"))]
pub(super) mod native {
    use gpui::{App, Bounds, Pixels, Size, Window};

    pub type Grab = ();

    pub fn float(_: &Window, _: Bounds<Pixels>, _: &App) {}

    pub fn grab(window: &Window) -> Option<Grab> {
        window.start_window_move();
        None
    }

    pub fn drag(_: &Window, _: Grab, _: &App) {}

    pub fn show_only(_: &Window, _: Option<Bounds<Pixels>>, _: &App) {}

    pub fn resize(window: &mut Window, size: Size<Pixels>, _: (bool, bool), _: &App) {
        window.resize(size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_play_glow_fades_before_the_edge_of_the_card() {
        let room = PAD.min(CONTROLS_H - BUTTON).min((Shape::of(&Mini { style: MiniStyle::Slim, ..Default::default() }).high - BUTTON) / 2.);
        let sigmas = (room - super::super::player_bar::PLAY_GROWS / 2.) / GLOW;
        assert!(sigmas > 2.3, "it is cut off at {sigmas:.1} sigmas");
    }

    #[test]
    fn it_opens_where_it_was_left_unless_that_screen_is_gone() {
        let screen = |x: f32| Bounds { origin: point(gpui::px(x), gpui::px(0.)), size: size(gpui::px(1920.), gpui::px(1080.)) };
        let card = Shape::of(&Mini::default()).window();
        let at = |saved, screens: &[Bounds<Pixels>]| {
            let b = place(saved, card, screens, screen(0.));
            (f32::from(b.origin.x), f32::from(b.origin.y))
        };
        let corner = (1920. - 316. - EDGE, EDGE);
        assert_eq!(at(None, &[screen(0.)]), corner);
        assert_eq!(at(Some((2500., 90.)), &[screen(0.), screen(1920.)]), (2500., 90.));
        assert_eq!(at(Some((2500., 90.)), &[screen(0.)]), corner);
        assert_eq!(at(Some((-20., 90.)), &[screen(0.)]), (-20., 90.));
        assert_eq!(at(Some((-300., 90.)), &[screen(0.)]), corner);
    }

    #[test]
    fn it_starts_out_as_it_always_was() {
        let mini = Mini::default();
        assert_eq!(Shape::of(&mini), Shape { small: 232., full: 316., high: 100., grows: true });
        assert!(mini.time && mini.volume && !mini.like && !mini.stay_open);
        assert_eq!((mini.size(), mini.solid()), (1., 1.));
    }
}
