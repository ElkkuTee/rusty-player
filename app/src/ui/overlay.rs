//! The mini player: a small window above all others, in one of eight places or wherever it was dragged.
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnimationExt, App, Bounds, Context, DispatchPhase, Entity, FontWeight, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, Pixels, Render, Size, SpringAnimation, Styled, Task, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, canvas, div, point, prelude::*, relative, size,
};

use super::player_bar::PlayerBar;
use super::stage::Stage;
use super::zoom::px;
use super::{Model, art, label, theme};
use engine::look::{Mini, MiniStyle, Place};

pub(super) use native::Grab;

const CARD: (f32, f32) = (312., 88.);
const SLIM: (f32, f32) = (400., 52.);
const TALL: (f32, f32) = (76., 248.);
const DOT: f32 = 72.;
const PAD: f32 = 12.;
const GAP: f32 = 12.;
const RING: f32 = 4.;
pub(super) const BUTTON: f32 = 32.;
pub(super) const GLOW: f32 = 3.;
const FOLD_AFTER: Duration = Duration::from_millis(350);
/// A window that lies still this long after a drag was put there on purpose.
const SETTLED: Duration = Duration::from_millis(160);
const LOOK: Duration = Duration::from_secs(1);
/// Let go this close to one of the eight places, and it goes there by itself.
const PULL: f32 = 170.;

/// How large it is, and how small it can get while nobody points at it.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Shape {
    style: MiniStyle,
    closed: (f32, f32),
    open: (f32, f32),
}

impl Shape {
    fn of(mini: &Mini, place: Option<Place>) -> Self {
        let style = mini.style.shape(place);
        // Larger letters need a little more height.
        let grown = f32::from(super::zoom::letters(100.)) / f32::from(px(100.));
        let more = |lines: f32| lines * (grown - 1.);
        let card = (CARD.0, CARD.1 + more(36.));
        let (closed, open) = match style {
            MiniStyle::Slim => {
                let slim = (SLIM.0, SLIM.1 + more(32.));
                (slim, slim)
            }
            MiniStyle::Tall => {
                let row = |on: bool| if on { BUTTON + 4. } else { 0. };
                let tall = (TALL.0, TALL.1 + row(mini.like) + row(mini.volume));
                (tall, tall)
            }
            MiniStyle::Dot => ((DOT, DOT), card),
            _ => (card, card),
        };
        Self { style, closed, open }
    }

    fn folds(self) -> bool {
        self.closed != self.open
    }

    fn window(self) -> Size<Pixels> {
        size(px(self.open.0), px(self.open.1))
    }

    fn round(self, open: bool) -> f32 {
        match self.style {
            MiniStyle::Slim => self.open.1 / 2.,
            MiniStyle::Tall => 22.,
            MiniStyle::Dot if !open => DOT / 2.,
            _ => 18.,
        }
    }
}

#[derive(Default)]
pub struct Fold {
    open: bool,
    left: Option<Instant>,
    shown: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// What decides where the window is and how large.
#[derive(Clone, PartialEq)]
struct Set {
    mini: Mini,
    at: Option<(f32, f32)>,
    letters: u16,
}

impl Set {
    fn of(m: &Model) -> Self {
        Self { mini: m.prefs.mini.clone(), at: m.prefs.overlay_at, letters: m.prefs.look.text() }
    }

    fn place(&self) -> Option<Place> {
        self.at.is_none().then_some(self.mini.place)
    }

    fn shape(&self) -> Shape {
        Shape::of(&self.mini, self.place())
    }
}

pub struct Overlay {
    bar: Entity<PlayerBar>,
    placing: Option<Task<()>>,
    set: Set,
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
    if engine::mobile() {
        return;
    }
    cx.observe(model, match_switch).detach();
    let watched = model.downgrade();
    // It makes room for a game or a film that fills the screen.
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(LOOK).await;
            let looked = watched.update(cx, |m, cx| {
                let away = m.prefs.overlay && !m.prefs.mini.over_games && engine::system::screen_is_taken();
                if std::mem::replace(&mut m.overlay_away, away) != away {
                    cx.notify();
                }
            });
            if looked.is_err() {
                break;
            }
        }
    })
    .detach();
    let model = model.clone();
    cx.defer(move |cx| match_switch(model, cx));
}

fn match_switch(model: Entity<Model>, cx: &mut App) {
    let m = model.read(cx);
    let (wanted, shown) = (m.prefs.overlay && !m.overlay_away, m.overlay_shown);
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

/// The part of a screen that no taskbar covers, and the whole of it.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Screen {
    whole: Bounds<Pixels>,
    free: Bounds<Pixels>,
}

fn screens(cx: &App) -> Vec<Screen> {
    let main = cx.primary_display();
    let mut out: Vec<Screen> = main.iter().map(|d| Screen { whole: d.bounds(), free: d.visible_bounds() }).collect();
    let others = cx.displays().into_iter().filter(|d| main.as_ref().is_none_or(|m| m.id() != d.id()));
    out.extend(others.map(|d| Screen { whole: d.bounds(), free: d.visible_bounds() }));
    if out.is_empty() {
        out.push(Screen { whole: Bounds::default(), free: Bounds::default() });
    }
    out
}

fn spot(place: Place, size: Size<Pixels>, screen: Screen, gap: Pixels) -> Bounds<Pixels> {
    let ((across, down), free) = (place.at(), screen.free);
    let left = free.left() + gap + (free.size.width - size.width - gap * 2.) * across;
    let top = free.top() + gap + (free.size.height - size.height - gap * 2.) * down;
    Bounds { origin: point(left, top), size }
}

/// Where the window goes. The main screen is the first one.
fn wanted(set: &Set, screens: &[Screen]) -> Bounds<Pixels> {
    let size = super::zoom::within(set.mini.size(), || set.shape().window());
    if let Some((x, y)) = set.at {
        let there = Bounds { origin: point(gpui::px(x), gpui::px(y)), size };
        if screens.iter().any(|s| s.whole.contains(&there.center())) {
            return there;
        }
    }
    let on = set.mini.screen.and_then(|(x, y)| screens.iter().find(|s| s.whole.origin == point(gpui::px(x), gpui::px(y)))).unwrap_or(&screens[0]);
    spot(set.mini.place, size, *on, gpui::px(set.mini.gap.wide()))
}

/// The place that a dragged window was let go near, and its screen.
fn nearest(set: &Set, now: Bounds<Pixels>, screens: &[Screen]) -> Option<(Place, Screen)> {
    let screen = *screens.iter().find(|s| s.whole.contains(&now.center()))?;
    let far = |place: Place| {
        let mini = Mini { place, ..set.mini.clone() };
        let size = super::zoom::within(mini.size(), || Shape::of(&mini, Some(place)).window());
        let there = spot(place, size, screen, gpui::px(mini.gap.wide())).center();
        let (dx, dy) = (f32::from(there.x - now.center().x), f32::from(there.y - now.center().y));
        dx.hypot(dy)
    };
    let (place, far) = Place::ALL.iter().map(|&p| (p, far(p))).min_by(|a, b| a.1.total_cmp(&b.1))?;
    (far < PULL).then_some((place, screen))
}

fn open(model: &Entity<Model>, cx: &mut App) -> Task<gpui::Result<WindowHandle<Overlay>>> {
    let set = Set::of(model.read(cx));
    let bounds = wanted(&set, &screens(cx));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        display_id: cx.displays().iter().find(|d| d.bounds().contains(&bounds.center())).map(|d| d.id()),
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let model = model.clone();
    cx.open_window(options, move |window, cx| {
        native::float(window, bounds, cx);
        cx.new(|cx| {
            cx.observe_window_bounds(window, Overlay::moved).detach();
            cx.observe_in(&model, window, Overlay::follow_settings).detach();
            Overlay { bar: cx.new(|cx| PlayerBar::new(model, cx).into_overlay()), placing: None, set }
        })
    })
}

impl Overlay {
    fn held(&self, cx: &App) -> bool {
        self.bar.read(cx).grab.get().is_some()
    }

    fn follow_settings(&mut self, model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) {
        let set = Set::of(model.read(cx));
        if set != self.set && !self.held(cx) {
            let resized = set.shape() != self.set.shape() || set.mini.size_pct != self.set.mini.size_pct;
            self.set = set;
            if resized || self.set.at.is_none() {
                native::move_to(window, wanted(&self.set, &screens(cx)), cx);
            }
            cx.notify();
        }
    }

    fn moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.placing = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(SETTLED).await;
                match this.update_in(cx, Self::settle) {
                    Ok(false) => {}
                    _ => break,
                }
            }
        }));
    }

    /// Remembers where it was put. False while someone still holds it.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.held(cx) {
            return false;
        }
        let (now, screens) = (window.bounds(), screens(cx));
        let put = wanted(&self.set, &screens);
        let near = |a: Pixels, b: Pixels| (a - b).abs() < gpui::px(2.);
        if near(now.origin.x, put.origin.x) && near(now.origin.y, put.origin.y) {
            return true;
        }
        let model = self.bar.read(cx).model.clone();
        let snap = nearest(&self.set, now, &screens);
        model.update(cx, |m, cx| {
            match snap {
                Some((place, screen)) => {
                    m.prefs.overlay_at = None;
                    m.prefs.mini.place = place;
                    m.prefs.mini.screen = (screen != screens[0]).then(|| (screen.whole.origin.x.into(), screen.whole.origin.y.into()));
                }
                None => m.prefs.overlay_at = Some((now.origin.x.into(), now.origin.y.into())),
            }
            m.prefs.save();
            cx.notify();
        });
        // The same place again changes no setting, but the window still has to go back there.
        if snap.is_some() {
            self.set = Set::of(model.read(cx));
            native::move_to(window, wanted(&self.set, &screens), cx);
        }
        true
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
            let held = grab.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                if e.pressed_button != Some(MouseButton::Left) {
                    held.set(None);
                } else if let Some(at) = held.get() {
                    native::drag(window, at, cx);
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, _| {
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                    grab.set(None);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// While it is folded, clicks beside it go to what lies behind the window.
fn let_clicks_through(open: bool, shape: Shape, shown: Rc<Cell<Option<Bounds<Pixels>>>>) -> impl IntoElement {
    canvas(
        move |card, window, cx| {
            let small = (card.size.width - px(shape.closed.0)).abs() < gpui::px(1.);
            let part = (!open && shape.folds() && small).then_some(card);
            if (open || !shape.folds() || part.is_some()) && shown.replace(part) != part {
                native::show_only(window, part, cx);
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

fn small(button: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    button.size(px(BUTTON)).flex_none().rounded(px(10.)).occlude()
}

fn time_line(done: f32) -> gpui::Div {
    div().w_full().h(px(3.)).rounded(px(1.5)).bg(theme::track()).child(div().h_full().w(relative(done)).rounded(px(1.5)).bg(theme::accent()))
}

/// The time of the song around the dot.
fn ring(done: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let half = f32::from(px(RING)) / 2.;
            let (middle, reach) = (b.center(), f32::from(b.size.width) / 2. - half);
            let at = |turn: f32| {
                let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
                point(middle.x + gpui::px(sin * reach), middle.y - gpui::px(cos * reach))
            };
            let mut arc = |from: f32, to: f32, ink: gpui::Rgba| {
                let mut path = PathBuilder::stroke(px(RING));
                path.move_to(at(from));
                // Two halves, because one arc can't go all the way around.
                let half_way = (from + to) / 2.;
                for stop in [half_way, to] {
                    path.arc_to(point(gpui::px(reach), gpui::px(reach)), gpui::px(0.), false, true, at(stop));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, ink);
                }
            };
            arc(0., 0.9999, theme::track());
            if done > 0.002 {
                arc(0., done.min(0.9999), theme::accent());
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn opens_app(part: gpui::Div) -> gpui::Stateful<gpui::Div> {
    part.id("overlay-cover").occlude().cursor_pointer().on_click(|_, _, cx| cx.defer(show_app))
}

struct Face {
    mini: Mini,
    open: bool,
    item: Option<engine::player::Entity>,
    done: f32,
}

impl Face {
    fn title(&self) -> gpui::Div {
        match &self.item {
            Some(i) => label(i.name().to_owned(), 14., FontWeight::SEMIBOLD, theme::text()).line_height(relative(1.25)).truncate(),
            None => label("Nothing playing", 14., FontWeight::SEMIBOLD, theme::soft()).truncate(),
        }
    }

    fn artist(&self) -> Option<gpui::Div> {
        Some(label(self.item.as_ref()?.artists(), 13., FontWeight::NORMAL, theme::soft()).line_height(relative(1.25)).truncate())
    }

    fn timed(&self) -> bool {
        self.mini.time && self.item.is_some()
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

    fn mini_volume(&self, face: &Face, line: bool, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let line = line.then(|| self.volume(cx).occlude().w(px(48.)).mr(px(6.)));
        face.mini.volume.then(|| div().flex_none().flex().items_center().child(small(self.mute(cx))).children(line))
    }

    fn mini_close(cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        small(Self::button("overlay-close", "close", 12., theme::text_3())).on_click(cx.listener(|this, _, _, cx| this.model.update(cx, switch)))
    }

    fn mini_card(&self, face: &Face, cover: gpui::AnyElement, cx: &mut Context<Self>) -> gpui::Div {
        let open = face.open;
        let top = div().h(px(20.)).flex().items_center().gap(px(4.)).child(face.title().flex_1().min_w_0()).when(open, |d| d.child(Self::mini_close(cx).size(px(24.)).mr(px(-6.))));
        let resting = div().flex().flex_col().gap(px(8.)).children(face.artist()).when(face.timed(), |d| d.child(time_line(face.done)));
        let buttons = div()
            .debug_selector(|| "mini-end".into())
            .h(px(BUTTON + 2.))
            .ml(px(-6.))
            .flex()
            .items_center()
            .children([small(Self::prev(cx)), self.play(cx).occlude(), small(Self::next(cx))])
            .child(div().flex_1())
            .children(self.mini_like(face, cx))
            .children(self.mini_volume(face, true, cx));
        let seek = face.mini.time.then(|| self.seek(cx).debug_selector(|| "mini-seek".into()).w_full().h(px(12.)).occlude());
        let names = div().flex_1().min_w_0().flex().flex_col().justify_center().child(top);
        let names = if open { names.child(buttons).children(seek) } else { names.child(resting) };
        div().size_full().px(px(PAD)).flex().items_center().gap(px(GAP)).child(opens_app(div()).child(cover)).child(names)
    }

    fn mini_slim(&self, face: &Face, cover: gpui::AnyElement, cx: &mut Context<Self>) -> gpui::Div {
        let names = div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(face.title()).children(face.artist()).when(face.timed(), |d| d.child(time_line(face.done)));
        let end = div().debug_selector(|| "mini-end".into()).flex().flex_none().items_center();
        let end = if face.open { end.child(small(Self::prev(cx))) } else { end };
        let end = end.child(self.play(cx).occlude()).child(small(Self::next(cx)));
        let end = if face.open { end.children(self.mini_like(face, cx)).children(self.mini_volume(face, true, cx)).child(Self::mini_close(cx)) } else { end };
        div().size_full().pl(px(10.)).pr(px(8.)).flex().items_center().gap(px(10.)).child(opens_app(div()).child(cover)).child(names).child(end)
    }

    fn mini_tall(&self, face: &Face, cover: gpui::AnyElement, cx: &mut Context<Self>) -> gpui::Div {
        let open = face.open;
        let end = div()
            .debug_selector(|| "mini-end".into())
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .children([small(Self::prev(cx)), self.play(cx).occlude(), small(Self::next(cx))])
            .children(self.mini_like(face, cx))
            .children(self.mini_volume(face, false, cx));
        let close = Self::mini_close(cx).h(px(22.)).opacity(if open { 1. } else { 0. });
        div()
            .size_full()
            .pt(px(10.))
            .pb(px(6.))
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .child(opens_app(div()).child(cover))
            .child(div().debug_selector(|| "mini-seek".into()).w(px(56.)).h(px(3.)).when(face.timed(), |d| d.child(time_line(face.done))))
            .child(end)
            .child(close)
    }

    pub(super) fn overlay(&mut self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let set = Set::of(self.model.read(cx));
        let (shape, mini) = (set.shape(), set.mini);
        let open = self.unfold(mini.stay_open, window, cx);
        let screen = window.display(cx).map(|d| d.bounds()).unwrap_or_default();
        let middle = window.bounds().center();
        let (right, low) = (middle.x > screen.center().x, middle.y > screen.center().y);

        let (item, position) = (self.model.read(cx).front().cloned(), self.position(cx));
        let done = item.as_ref().map_or(0., |i| (position / i.duration_ms().max(1.)) as f32).clamp(0., 1.);
        let dot = shape.style == MiniStyle::Dot && !open;
        let side = match shape.style {
            _ if dot => 40.,
            MiniStyle::Slim => 36.,
            MiniStyle::Tall => 56.,
            _ => 64.,
        };
        let cover = self.model.update(cx, |m, _| m.cover(item.as_ref().and_then(|i| i.cover("default"))));
        let cover = art(cover, px(side), false).into_any_element();
        let face = Face { mini, open, item, done };
        let inside = match shape.style {
            _ if dot => div().size_full().flex().items_center().justify_center().when(face.timed(), |d| d.child(ring(done))).child(opens_app(div()).child(cover)),
            MiniStyle::Slim => self.mini_slim(&face, cover, cx),
            MiniStyle::Tall => self.mini_tall(&face, cover, cx),
            _ => self.mini_card(&face, cover, cx),
        };
        let card = div()
            .id("overlay")
            .debug_selector(|| "mini".into())
            .relative()
            .flex_none()
            .overflow_hidden()
            .bg(theme::panel().opacity(face.mini.solid()))
            .border_1()
            .border_color(theme::line())
            .rounded(px(shape.round(open)))
            .text_color(theme::text())
            .font_family(theme::font())
            .on_mouse_down(MouseButton::Left, {
                let grab = self.grab.clone();
                move |_, window, _| grab.set(native::grab(window))
            })
            .child(follow_mouse(self.grab.clone()))
            .child(let_clicks_through(open, shape, self.fold.shown.clone()))
            .child(inside)
            .with_spring("overlay-card", spring(open), move |el, t| el.w(between(t, shape.closed.0, shape.open.0)).h(between(t, shape.closed.1, shape.open.1)));
        div().size_full().flex().when(right, |d| d.justify_end()).when(!low, |d| d.items_start()).when(low, |d| d.items_end()).child(card).into_any_element()
    }
}

impl super::shell::Shell {
    /// The small screen in the settings where the place is picked.
    pub(super) fn mini_place(&mut self, p: &engine::store::Prefs, cx: &mut Context<Self>) -> gpui::AnyElement {
        let place = p.overlay_at.is_none().then_some(p.mini.place);
        let pick = |this: &mut Self, place, cx: &mut Context<Self>| {
            this.edit_prefs(cx, |p| {
                p.mini.place = place;
                p.overlay_at = None;
            });
        };
        let screen = self.screen_picker("mini-place", place, pick, cx);
        let name = super::settings::heading(place.map_or("Your own place", Place::name));
        let words = div().flex().flex_col().gap(px(4.)).min_w_0().child(name).child(label("You can also drag it", 14., FontWeight::NORMAL, theme::soft()));
        super::settings::part("Where it sits", div().flex().items_center().gap(px(24.)).child(screen).child(words))
    }
}

#[cfg(target_os = "windows")]
pub(super) mod native {
    use gpui::{App, Bounds, Pixels, Window};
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

    /// Puts the window somewhere else, or in another size.
    pub fn move_to(window: &mut Window, to: Bounds<Pixels>, cx: &App) {
        let Some(h) = crate::tray::hwnd(window) else { return };
        let [x, y, w, tall] = [to.origin.x, to.origin.y, to.size.width, to.size.height].map(|v| scaled(window, v));
        put(h, (x, y, w, tall), 0, cx);
    }
}

#[cfg(not(target_os = "windows"))]
pub(super) mod native {
    use gpui::{App, Bounds, Pixels, Window};

    pub type Grab = ();

    pub fn float(_: &Window, _: Bounds<Pixels>, _: &App) {}

    pub fn grab(window: &Window) -> Option<Grab> {
        window.start_window_move();
        None
    }

    pub fn drag(_: &Window, _: Grab, _: &App) {}

    pub fn show_only(_: &Window, _: Option<Bounds<Pixels>>, _: &App) {}

    pub fn move_to(window: &mut Window, to: Bounds<Pixels>, _: &App) {
        window.resize(to.size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: f32) -> Screen {
        let whole = Bounds { origin: point(gpui::px(x), gpui::px(0.)), size: size(gpui::px(1920.), gpui::px(1080.)) };
        Screen { whole, free: Bounds { size: size(gpui::px(1920.), gpui::px(1040.)), ..whole } }
    }

    fn set(mini: Mini, at: Option<(f32, f32)>) -> Set {
        Set { mini, at, letters: 100 }
    }

    fn at(set: &Set, screens: &[Screen]) -> (f32, f32) {
        let b = wanted(set, screens);
        (f32::from(b.origin.x), f32::from(b.origin.y))
    }

    #[test]
    fn it_stays_where_it_was_dragged_unless_that_screen_is_gone() {
        let left = |x, y| set(Mini::default(), Some((x, y)));
        let corner = (1920. - 312. - 20., 20.);
        assert_eq!(at(&set(Mini::default(), None), &[screen(0.)]), corner);
        assert_eq!(at(&left(2500., 90.), &[screen(0.), screen(1920.)]), (2500., 90.));
        assert_eq!(at(&left(2500., 90.), &[screen(0.)]), corner);
        assert_eq!(at(&left(-20., 90.), &[screen(0.)]), (-20., 90.));
        assert_eq!(at(&left(-300., 90.), &[screen(0.)]), corner);
    }

    #[test]
    fn every_place_is_on_the_screen_and_above_the_taskbar() {
        for &style in MiniStyle::ALL {
            for &place in Place::ALL {
                for gap in [engine::look::Gap::None, engine::look::Gap::Big] {
                    let mini = Mini { style, place, gap, like: true, volume: true, ..Default::default() };
                    let (b, free) = (wanted(&set(mini, None), &[screen(0.)]), screen(0.).free);
                    assert!(b.left() >= free.left() && b.top() >= free.top() && b.right() <= free.right() && b.bottom() <= free.bottom(), "{style:?} {place:?}: {b:?}");
                }
            }
        }
    }

    #[test]
    fn letting_go_near_a_place_puts_it_there() {
        let (set, screens) = (set(Mini::default(), None), [screen(0.), screen(1920.)]);
        let drop = |x: f32, y: f32| {
            let now = Bounds { origin: point(gpui::px(x), gpui::px(y)), size: size(gpui::px(312.), gpui::px(88.)) };
            nearest(&set, now, &screens).map(|(place, on)| (place, on == screens[1]))
        };
        assert_eq!(drop(30., 900.), Some((Place::BottomLeft, false)));
        assert_eq!(drop(1920. + 780., 40.), Some((Place::TopMiddle, true)), "on the other screen");
        assert_eq!(drop(500., 400.), None, "in the middle it stays free");
    }

    #[test]
    fn it_follows_to_the_main_screen_when_its_own_is_gone() {
        let mini = Mini { screen: Some((1920., 0.)), place: Place::TopLeft, ..Default::default() };
        assert_eq!(at(&set(mini.clone(), None), &[screen(0.), screen(1920.)]), (1940., 20.));
        assert_eq!(at(&set(mini, None), &[screen(0.)]), (20., 20.));
    }
}
