use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Bounds, Context, ElementId, Entity, FontWeight, IntoElement,
    MouseButton, ParentElement, Pixels, Point, Render, Rgba, Styled, Window, canvas, div,
    prelude::*, relative,
};

use super::{Model, art, icon, label, theme};
use super::zoom::px;
use super::touch::Hot as _;
use crate::nav::Route;
use crate::player::Repeat;
use crate::state::fmt_time;

pub(super) const BAR_H: f32 = 80.;
pub(super) const PLAY_GROWS: f32 = 2.;
const WHEEL_LINE: f32 = 100. / 3.;
const WHEEL_PER_CENT: f32 = 20.;
const ROOMY: f32 = 720.;
const UNDO_FOR: std::time::Duration = std::time::Duration::from_secs(5);

type Slide = fn(&mut PlayerBar, f32, bool, &mut Context<PlayerBar>);

pub struct PlayerBar {
    pub(super) model: Entity<Model>,
    seek_bounds: Rc<Cell<Bounds<Pixels>>>,
    volume_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub(super) held: Option<&'static str>,
    seeking: Option<f32>,
    undo: Option<(std::time::Instant, String)>,
    overlay: bool,
    pub(super) sleep_open: bool,
    room: Rc<Cell<Bounds<Pixels>>>,
    wheeled: f32,
    pub(super) fold: super::overlay::Fold,
    pub(super) grab: Rc<Cell<Option<super::overlay::Grab>>>,
}

pub(super) fn title_size(title: &str) -> f32 {
    match title.chars().count() {
        0..=24 => 16.,
        25..=40 => 14.,
        _ => 13.,
    }
}

pub(super) fn fraction(bounds: Bounds<Pixels>, at: Point<Pixels>) -> f32 {
    let w = f32::from(bounds.size.width);
    if w <= 0.0 { 0.0 } else { (f32::from(at.x - bounds.origin.x) / w).clamp(0.0, 1.0) }
}

pub(super) fn measure(cell: &Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    let cell = cell.clone();
    canvas(move |b, _, _| cell.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

pub(super) fn follow_mouse<T: 'static>(cx: &Context<T>, on: impl Fn(&mut T, Point<Pixels>, bool, &mut Context<T>) + 'static) -> impl IntoElement {
    let (view, on) = (cx.weak_entity(), Rc::new(on));
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let (up_view, up) = (view.clone(), on.clone());
            window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, _, cx| {
                if phase == gpui::DispatchPhase::Capture {
                    let _ = view.update(cx, |this, cx| on(this, e.position, e.pressed_button != Some(MouseButton::Left), cx));
                }
            });
            window.on_mouse_event(move |e: &gpui::MouseUpEvent, phase, _, cx| {
                if phase == gpui::DispatchPhase::Capture && e.button == MouseButton::Left {
                    let _ = up_view.update(cx, |this, cx| up(this, e.position, true, cx));
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Every step draws the window again, so a phone takes fewer.
const PROGRESS: Duration = Duration::from_millis(if crate::MOBILE { 500 } else { 250 });

impl PlayerBar {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        cx.observe(&model, |_, _, cx| cx.notify()).detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PROGRESS).await;
                let alive = this.update(cx, |bar, cx| {
                    let m = bar.model.read(cx);
                    if m.heard().0 && (m.window_active || !crate::MOBILE) {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            model,
            seek_bounds: Rc::default(),
            volume_bounds: Rc::default(),
            held: None,
            seeking: None,
            undo: None,
            overlay: false,
            sleep_open: false,
            room: Rc::default(),
            wheeled: 0.,
            fold: Default::default(),
            grab: Rc::default(),
        }
    }

    pub fn into_overlay(self) -> Self {
        Self { overlay: true, ..self }
    }

    pub(super) fn button(id: &'static str, name: &str, size: f32, color: Rgba) -> gpui::Stateful<gpui::Div> {
        Self::button_of(32., id, name, size, color)
    }

    pub(super) fn button_of(wide: f32, id: &'static str, name: &str, size: f32, color: Rgba) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .relative()
            .size(px(wide))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .child(super::motion::halo(id, theme::haze(), wide / 2.))
            .child(icon(name, size, color))
    }

    fn slider(&self, id: &'static str, cell: &Rc<Cell<Bounds<Pixels>>>, value: f32, slide: Slide, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let lit = id == "seek";
        let (pressed, at) = (cell.clone(), cell.clone());
        div()
            .id(id)
            .group(id)
            .relative()
            .h(px(if crate::mobile() { 28. } else { 16. }))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(measure(cell))
            .child(follow_mouse(cx, move |bar: &mut Self, to, released, cx| {
                if bar.held == Some(id) {
                    bar.held = (!released).then_some(id);
                    slide(bar, fraction(at.get(), to), released, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.held = Some(id);
                    slide(this, fraction(pressed.get(), e.position), false, cx);
                }),
            )
            .child(super::touch::drag(cell, cx, {
                let at = cell.clone();
                move |bar: &mut Self, to, done, cx| slide(bar, fraction(at.get(), to), done, cx)
            }))
            .child(
                div()
                    .w_full()
                    .h(px(4.))
                    .rounded(px(2.))
                    .bg(theme::track())
                    .child(
                        div()
                            .relative()
                            .h_full()
                            .w(relative(value.clamp(0.0, 1.0)))
                            .rounded(px(2.))
                            .bg(if lit { theme::accent() } else { theme::text() })
                            .when(lit, |d| d.shadow(vec![theme::glow(theme::accent(), 0.4, 9.)]))
                            .group_hover(id, |s| s.bg(theme::accent()))
                            .child(
                                div()
                                    .absolute()
                                    .right(px(-6.))
                                    .top(px(-4.))
                                    .size(px(12.))
                                    .rounded_full()
                                    .bg(theme::text())
                                    // A finger can't look for it first.
                                    .opacity(if crate::mobile() { 1. } else { 0. })
                                    .group_hover(id, |s| s.opacity(1.)),
                            ),
                    ),
            )
    }

    pub(super) fn act(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Model)) {
        self.model.update(cx, |m, cx| {
            f(m);
            cx.notify();
        });
    }

    fn slide_volume(&mut self, to: f32, settled: bool, cx: &mut Context<Self>) {
        self.act(cx, |m| m.set_volume((to * 100.).round() as u8, settled));
    }

    pub(super) fn wheel_volume(&mut self, e: &gpui::ScrollEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.wheeled += f32::from(e.delta.pixel_delta(gpui::px(WHEEL_LINE)).y) / WHEEL_PER_CENT;
        let step = if self.model.read(cx).remote.is_some() { 5. } else { 1. };
        let by = (self.wheeled / step).trunc() * step;
        if by != 0. {
            self.wheeled -= by;
            self.act(cx, |m| m.set_volume((f32::from(m.playback.volume) + by).clamp(0., 100.) as u8, true));
        }
    }

    fn slide_seek(&mut self, to: f32, settled: bool, cx: &mut Context<Self>) {
        self.seeking = (!settled).then_some(to);
        self.act(cx, |m| {
            if settled {
                m.seek_to(to);
            }
        });
    }

    pub(super) fn position(&self, cx: &Context<Self>) -> f64 {
        let m = self.model.read(cx);
        self.seeking.map_or_else(|| m.heard().1, |f| f64::from(f) * m.front_long())
    }
}

impl PlayerBar {
    pub(super) fn prev(cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        Self::button("prev", "prev", 20., theme::text_2()).on_click(cx.listener(|this, _, _, cx| this.act(cx, |m| m.skip_prev())))
    }

    pub(super) fn next(cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        Self::next_of(32., cx)
    }

    pub(super) fn next_of(wide: f32, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        Self::button_of(wide, "next", "next", 20., theme::text_2()).on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::skip_next)))
    }

    pub(super) fn play(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let name = if self.model.read(cx).heard().0 { "pause" } else { "play" };
        let small = self.overlay;
        let size = if small { super::overlay::BUTTON } else { 40. };
        div()
            .id("play")
            .size(px(size + 4.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(super::motion::over("play-face", div(), move |t| {
                let glows = if small {
                    vec![theme::glow(theme::accent(), 0.45 + 0.15 * t, super::overlay::GLOW)]
                } else {
                    vec![theme::glow(theme::accent(), 0.16 + 0.12 * t, 14.), theme::glow(theme::accent(), 0.1 + 0.08 * t, 30.)]
                };
                div()
                    .size(px(size + PLAY_GROWS * t))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(theme::mix(theme::accent(), theme::accent_hi(), t))
                    .shadow(glows)
                    .child(icon(name, size / 2., theme::on_accent()))
                    .into_any_element()
            }))
            .on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::toggle_play)))
    }

    pub(super) fn seek(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let (pos, dur) = (self.position(cx), self.model.read(cx).front_long());
        self.slider("seek", &self.seek_bounds, if dur > 0.0 { (pos / dur) as f32 } else { 0.0 }, Self::slide_seek, cx)
    }

    pub(super) fn mute(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let name = match self.model.read(cx).playback.volume {
            0 => "volume-off",
            1..50 => "volume-low",
            _ => "volume",
        };
        Self::button("mute", name, 18., theme::text_2()).on_scroll(cx.listener(|this, e, _, cx| this.wheel_volume(e, cx))).on_click(cx.listener(|this, _, _, cx| {
            this.act(cx, |m| {
                let c = m.toggle_mute();
                m.send([c]);
            })
        }))
    }

    pub(super) fn volume(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        self.slider("volume", &self.volume_bounds, f32::from(self.model.read(cx).playback.volume) / 100.0, Self::slide_volume, cx)
            .on_scroll(cx.listener(|this, e, _, cx| this.wheel_volume(e, cx)))
    }
}

impl Render for PlayerBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.overlay {
            return self.overlay(window, cx);
        }
        if super::room::phone() {
            return self.phone(cx);
        }
        let p = self.model.read(cx).playback.clone();
        let pos = self.position(cx);
        let dur = p.duration_ms();
        let has_item = p.item.is_some();
        let accent_if = |on: bool| if on { theme::accent() } else { theme::text_2() };

        let mut left = div().flex_grow(1.).flex_basis(px(0.)).min_w_0().flex().items_center().gap(px(12.));
        if let Some(item) = &p.item {
            let url = item.cover("default").map(str::to_owned);
            let cover = self.model.update(cx, |m, _| m.cover(url.as_deref()));
            let link = |id: &'static str, el: gpui::Div, uri: Option<&str>| {
                let route = uri.and_then(Route::from_uri);
                el.id(id).when_some(route, |d, r| {
                    d.cursor_pointer().hover(|s| s.underline()).on_click(cx.listener(move |this, _, _, cx| {
                        let r = r.clone();
                        this.act(cx, |m| m.go_to = Some(r));
                    }))
                })
            };
            let title = label(item.name().to_owned(), title_size(item.name()), FontWeight::BOLD, theme::text()).truncate();
            let artists = label(item.artists(), if item.artists().len() > 32 { 12. } else { 13. }, FontWeight::NORMAL, theme::text_2());
            let front = div()
                .id("bar-cover")
                .flex_none()
                .cursor_pointer()
                .rounded_full()
                .tooltip(super::tip("Now playing"))
                .child(art(cover, px(56.), px(28.)))
                .on_click(cx.listener(|this, _, _, cx| this.act(cx, |m| m.show_side(super::SideTab::Playing))));
            left = left.child(front).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .min_w_0()
                    .line_height(relative(1.2))
                    .child(link("bar-title", title, item.album_uri()))
                    .child(link("bar-artist", artists, item.artist_uri()))
                    .children(
                        self.model
                            .read(cx)
                            .remote
                            .as_ref()
                            .filter(|r| !p.is_this_device(&r.device))
                            .map(|r| label(format!("Playing on {}", r.device), 12., FontWeight::SEMIBOLD, theme::accent())),
                    ),
            );
            if p.signed_in == Some(true)
                && let (Some(saved), Some(uri)) = (p.saved, p.uri().map(str::to_owned))
            {
                let undo_uri = uri.clone();
                let can_undo = saved && self.undo.as_ref().is_some_and(|(at, u)| *u == uri && at.elapsed() < UNDO_FOR);
                left = left
                    .child(Self::button("like", if saved { "liked" } else { "like" }, 22., accent_if(saved)).on_click(
                        cx.listener(move |this, e, _, cx| {
                            if this.model.update(cx, |m, _| m.just_dismissed(e)) {
                                return;
                            }
                            let uri = uri.clone();
                            if !saved {
                                this.undo = Some((std::time::Instant::now(), uri.clone()));
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor().timer(UNDO_FOR).await;
                                    this.update(cx, |_, cx| cx.notify()).ok();
                                })
                                .detach();
                            }
                            this.act(cx, |m| {
                                if saved {
                                    m.add_open = !m.add_open;
                                } else {
                                    m.set_saved(uri, true);
                                }
                            });
                        }),
                    ))
                    .when(can_undo, |d| {
                        d.child(super::menu::reveal(
                            div()
                                .id("like-undo")
                                .h(px(28.))
                                .px(px(12.))
                                .flex()
                                .items_center()
                                .rounded_full()
                                .bg(theme::raised())
                                .hot(theme::selected())
                                .cursor_pointer()
                                .child(label("Undo", 12., FontWeight::SEMIBOLD, theme::text()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.undo = None;
                                    let uri = undo_uri.clone();
                                    this.act(cx, |m| {
                                        m.set_saved(uri, false);
                                        m.add_open = false;
                                    });
                                })),
                            "like-undo-in",
                            0.,
                        ))
                    });
            }
        }

        let controls = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(Self::button("shuffle", "shuffle", 18., accent_if(p.shuffle)).on_click(cx.listener(
                |this, _, _, cx| this.act(cx, |m| {
                    let c = m.playback.toggle_shuffle();
                    m.send([c]);
                }),
            )))
            .child(Self::prev(cx))
            .child(self.play(cx))
            .child(Self::next(cx))
            .child(
                Self::button(
                    "repeat",
                    if p.repeat == Repeat::Track { "repeat-one" } else { "repeat" },
                    18.,
                    accent_if(p.repeat != Repeat::Off),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.act(cx, |m| {
                        let cmds = m.playback.cycle_repeat();
                        m.send(cmds);
                    })
                })),
            );

        let time = |t: String| div().text_size(super::zoom::letters(12.)).text_color(theme::soft()).child(t);
        let progress_row = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(time(if has_item { fmt_time(pos) } else { String::new() }))
            .child(self.seek(cx).flex_1())
            .child(time(if has_item { fmt_time(dur) } else { String::new() }));

        let remote = self.model.read(cx).remote.is_some();
        let width = super::zoom::unpx(self.room.get().size.width);
        let roomy = width == 0. || width >= ROOMY;
        let jam = super::jam::bar_pill(&self.model, cx);
        let volume = div()
            .flex_grow(1.)
            .flex_basis(px(0.))
            .flex()
            .justify_end()
            .items_center()
            .gap(px(4.))
            .children(jam)
            .child(
                Self::button("lyrics", "lyrics", 18., accent_if(*self.model.read(cx).history.current() == Route::Lyrics))
                    .on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::toggle_lyrics))),
            )
            .child(
                Self::button("bar-queue", "queue", 18., accent_if(self.model.read(cx).side_open && self.model.read(cx).side_tab == super::SideTab::Queue))
                    .on_click(cx.listener(|this, _, _, cx| this.act(cx, |m| m.show_side(super::SideTab::Queue)))),
            )
            .child(
                Self::button("devices", "devices", 18., accent_if(remote || self.model.read(cx).devices_open)).on_click(cx.listener(
                    |this, e, _, cx| {
                        this.model.update(cx, |m, cx| {
                            if m.just_dismissed(e) {
                                return;
                            }
                            m.toggle_devices();
                            cx.notify();
                        })
                    },
                )),
            )
            .child(self.sleep_button(roomy, cx))
            .child(self.mute(cx))
            .when(roomy, |d| d.child(self.volume(cx).debug_selector(|| "bar-volume".into()).w(px(84.)).ml(px(6.))));

        theme::floating(div(), BAR_H / 2.)
            .id(ElementId::from("bar"))
            .h(px(BAR_H))
            .flex_none()
            .w_full()
            .pl(px(12.))
            .pr(px(24.))
            .flex()
            .items_center()
            .gap(px(24.))
            .relative()
            .child(measure(&self.room))
            .child(left)
            .child(
                div()
                    .flex_grow(1.5)
                    .flex_basis(px(0.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.))
                    .child(controls)
                    .child(progress_row),
            )
            .child(volume)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{Msg, Request};
    use crate::player::{Command, Event, soloist::Update};
    use gpui::{AppContext, Modifiers, point};

    #[gpui::test]
    fn a_held_slider_follows_the_mouse_until_it_is_released(cx: &mut gpui::TestAppContext) {
        let (tx, rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        let bar_model = model.clone();
        let (bar, cx) = cx.add_window_view(|_, cx| PlayerBar::new(bar_model, cx));
        cx.run_until_parked();
        let sent = || -> Vec<u8> {
            std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|r| if let Request::Player(Command::SetVolume { volume }) = r { Some(volume) } else { None }).collect()
        };
        let volume = |cx: &mut gpui::VisualTestContext| model.read_with(cx, |m, _| m.playback.volume);
        let line = bar.read_with(cx, |b, _| b.volume_bounds.get());
        let along = |f: f32, off: f32| point(line.origin.x + line.size.width * f, line.center().y + gpui::px(off));
        let (left, none) = (MouseButton::Left, Modifiers::default());

        cx.simulate_mouse_move(along(0.9, 0.), left, none);
        assert!(sent().is_empty(), "a drag that began elsewhere leaves it alone");
        cx.simulate_mouse_down(along(0.5, 0.), left, none);
        assert_eq!(volume(cx), 50);
        cx.simulate_mouse_move(along(0.7, -200.), left, none);
        assert_eq!(volume(cx), 70, "it follows far away from the line");
        model.update(cx, |m, cx| m.handle(Msg::Player(Update::Event(Event::VolumeChanged { volume: 50. })), cx));
        assert_eq!(volume(cx), 70, "a late answer does not pull it back");
        cx.simulate_mouse_move(along(-3., 40.), left, none);
        assert_eq!(volume(cx), 0, "past the end is the end");
        cx.simulate_mouse_move(along(0.3, 90.), left, none);
        cx.simulate_mouse_up(along(0.3, 90.), left, none);
        assert_eq!(sent(), [50, 70, 0, 30]);
        cx.simulate_mouse_move(along(0.8, 0.), None, none);
        assert_eq!(volume(cx), 30);
        model.update(cx, |m, cx| {
            m.volume_asked = None;
            m.handle(Msg::Player(Update::Event(Event::VolumeChanged { volume: 65. })), cx);
        });
        assert_eq!(volume(cx), 65, "a change made elsewhere still shows");
    }
}
