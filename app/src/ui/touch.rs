//! What a finger can do that a mouse cannot, and the other way round.
//!
//! gpui turns a touch into mouse events only once it knows what the finger wants: a tap presses and lets go in one
//! moment when the finger leaves, and a scroll never presses at all. So elements can't show by themselves that a
//! finger is on them. Here they hear it from the moment it lands.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, Context, DispatchPhase, Entity, Hitbox, HitboxBehavior, IntoElement, LongPressEvent, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point, Rgba,
    ScrollDelta, ScrollEvent, ScrollSource, Stateful, Styled, Task, TouchDragEvent, TouchEvent, TouchId, TouchPhase, WeakEntity, canvas, prelude::*,
};

/// Long enough to tell a tap from the start of a scroll.
const SURE: Duration = Duration::from_millis(70);
/// A quick tap still shows what it hit.
const FLASH: Duration = Duration::from_millis(110);
/// Android can take a touch away without a word, for its own gestures.
const FORGOTTEN: Duration = Duration::from_millis(2500);
/// Slower than this, in a frame, a list looks still and a tap is meant for what is under it.
const STILL: f32 = 1.5;
/// A list that was painted in the same place for this long stands, even if the push it got isn't used up. That happens at its ends.
const STANDS: Duration = Duration::from_millis(120);
/// The touch that stopped a list comes right after the list hears of it.
const CATCH: Duration = Duration::from_millis(60);

/// What points at an element.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) struct Near {
    pub mouse: bool,
    pub finger: bool,
}

/// What a touch is for, from landing until the next one lands.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Aim {
    /// It presses what is under it.
    #[default]
    Press,
    /// It only stops a list that was still moving.
    Stop,
    /// It opened a menu, and lifting the finger must not close that again.
    Menu,
}

#[derive(Default)]
struct Hand {
    aim: Aim,
    speed: f32,
    /// When a list was last seen somewhere else than before.
    moved: Option<Instant>,
    caught: Option<Instant>,
}

impl Hand {
    fn lands(&mut self, now: Instant) {
        let stops = self.caught.take().is_some_and(|at| now.duration_since(at) < CATCH);
        self.aim = if stops { Aim::Stop } else { Aim::Press };
        self.speed = 0.;
    }

    /// Hears every step of a list that a finger moves, also the ones after it let go.
    fn scrolls(&mut self, phase: TouchPhase, by: f32, now: Instant) {
        match phase {
            // A finger that lands on a moving list starts with a step of nothing.
            TouchPhase::Started if by == 0. => {
                let moves = self.speed > STILL && self.moved.is_some_and(|at| now.duration_since(at) < STANDS);
                self.caught = moves.then_some(now);
            }
            TouchPhase::Started => {
                self.caught = None;
                if self.aim == Aim::Stop {
                    self.aim = Aim::Press;
                }
            }
            TouchPhase::Moved => (self.speed, self.caught) = (by, None),
            TouchPhase::Ended => self.caught = None,
            TouchPhase::Cancelled => {}
        }
    }
}

/// The element under the finger.
struct Under {
    near: WeakEntity<Near>,
    shown: bool,
    _next: Task<()>,
}

thread_local! {
    static HAND: RefCell<Hand> = RefCell::default();
    static UNDER: RefCell<Option<Under>> = const { RefCell::new(None) };
    static OPENED: Cell<bool> = const { Cell::new(false) };
    /// Where each list was painted last.
    static PLACES: RefCell<Vec<(&'static str, Point<Pixels>)>> = const { RefCell::new(Vec::new()) };
}

fn aim() -> Aim {
    HAND.with_borrow(|h| h.aim)
}

/// Whether a finger holds something down right now.
#[cfg(test)]
pub(super) fn pressing() -> bool {
    UNDER.with_borrow(|u| u.as_ref().is_some_and(|u| u.shown && u.near.upgrade().is_some()))
}

fn show(near: &WeakEntity<Near>, on: bool, cx: &mut impl gpui::AppContext) {
    if let Some(near) = near.upgrade() {
        near.update(cx, |near, cx| {
            if near.finger != on {
                near.finger = on;
                cx.notify();
            }
        });
    }
}

fn let_go(cx: &mut App) {
    if let Some(under) = UNDER.take() {
        show(&under.near, false, cx);
    }
}

fn press(near: &Entity<Near>, cx: &mut App) {
    let near = near.downgrade();
    let shown = near.clone();
    let next = cx.spawn(async move |cx| {
        cx.background_executor().timer(SURE).await;
        cx.update(|cx| {
            show(&shown, true, cx);
            UNDER.with_borrow_mut(|under| under.iter_mut().for_each(|u| u.shown = true));
        });
        cx.background_executor().timer(FORGOTTEN).await;
        cx.update(|cx| show(&shown, false, cx));
    });
    UNDER.set(Some(Under { near, shown: false, _next: next }));
}

/// The finger lifts from what it pressed.
fn tapped(cx: &mut App) {
    let Some(Under { near, shown, _next }) = UNDER.take() else { return };
    if shown {
        return show(&near, false, cx);
    }
    show(&near, true, cx);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FLASH).await;
        cx.update(|cx| {
            // Another finger may be on it by now.
            let again = UNDER.with_borrow(|u| u.as_ref().is_some_and(|u| u.near == near && u.shown));
            if !again {
                show(&near, false, cx);
            }
        });
    })
    .detach();
}

/// Follows the finger. It has to be the first thing in the window, to hear everything first.
pub(super) fn fingers() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|e: &TouchDragEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && e.phase == TouchPhase::Started {
                    let_go(cx);
                    HAND.with_borrow_mut(|h| h.lands(Instant::now()));
                }
            });
            window.on_mouse_event(|e: &ScrollEvent, phase, _, cx| {
                let (DispatchPhase::Capture, ScrollSource::Touch, ScrollDelta::Pixels(by)) = (phase, e.source, e.delta) else { return };
                let by = f32::from(by.x).abs() + f32::from(by.y).abs();
                HAND.with_borrow_mut(|h| h.scrolls(e.touch_phase, by, Instant::now()));
                let_go(cx);
                if aim() == Aim::Menu {
                    cx.stop_propagation();
                }
            });
            window.on_mouse_event(|e: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left && window.last_input_was_touch() && aim() != Aim::Press {
                    cx.stop_propagation();
                }
            });
            window.on_mouse_event(|e: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || e.button != MouseButton::Left || !window.last_input_was_touch() {
                    return;
                }
                if aim() == Aim::Press {
                    tapped(cx);
                } else {
                    let_go(cx);
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// A long press opens the same menu as a right click. It has to be the last thing in the window, so that a text field can keep the press.
pub(super) fn menus() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|e: &LongPressEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || e.phase != TouchPhase::Started {
                    return;
                }
                cx.stop_propagation();
                if aim() != Aim::Press {
                    return;
                }
                let position = e.position;
                window.defer(cx, move |window, cx| {
                    OPENED.set(false);
                    let press = MouseDownEvent { button: MouseButton::Right, position, click_count: 1, ..Default::default() };
                    window.dispatch_event(PlatformInput::MouseDown(press), cx);
                    // That made gpui think a mouse is in use, which would leave its hover effects on.
                    let nobody = TouchEvent { id: TouchId(u64::MAX), phase: TouchPhase::Cancelled, position, predicted_position: None, force: None };
                    window.dispatch_event(PlatformInput::Touch(nobody), cx);
                    // Without a menu, lifting the finger is still a tap.
                    if OPENED.take() {
                        HAND.with_borrow_mut(|h| h.aim = Aim::Menu);
                        let_go(cx);
                        #[cfg(target_os = "android")]
                        crate::android::buzz();
                    }
                });
            });
        },
    )
    .absolute()
    .size_0()
}

/// The finger that just landed stopped something, so lifting it does nothing more.
pub(super) fn only_stops() {
    HAND.with_borrow_mut(|h| h.aim = Aim::Stop);
}

/// Something opened because of a long press.
pub(super) fn opened() {
    OPENED.set(true);
}

fn sensor(on: impl Fn(&Hitbox, &TouchDragEvent, DispatchPhase, &mut gpui::Window, &mut App) + 'static) -> gpui::Canvas<Hitbox> {
    canvas(
        |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |e: &TouchDragEvent, phase, window, cx| {
                if e.phase == TouchPhase::Started && hitbox.is_hovered(window) {
                    on(&hitbox, e, phase, window, cx);
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Tells `near` when a finger is on the element around this.
pub(super) fn feel(near: &Entity<Near>) -> impl IntoElement + use<> {
    let near = near.clone();
    // Inner elements hear it first, and only one of them is pressed.
    sensor(move |_, _, phase, _, cx| {
        if phase == DispatchPhase::Bubble && aim() == Aim::Press && UNDER.with_borrow(Option::is_none) {
            press(&near, cx);
        }
    })
}

/// Hears where a list is each time it is painted.
pub(super) fn seen(list: &'static str, at: Point<Pixels>) {
    let same = PLACES.with_borrow_mut(|places| match places.iter_mut().find(|(name, _)| *name == list) {
        Some((_, was)) => std::mem::replace(was, at) == at,
        None => {
            places.push((list, at));
            true
        }
    });
    if !same {
        HAND.with_borrow_mut(|h| h.moved = Some(Instant::now()));
    }
}

/// Belongs in everything that scrolls, to tell a list that moves from one that stands at its end.
pub(super) fn rides(list: &'static str) -> Option<impl IntoElement> {
    engine::mobile().then(|| canvas(|_, _, _| (), move |b, _, _, _| seen(list, b.origin)).absolute().top_0().left_0().size_0())
}

/// Belongs in what floats over a list: a tap there always counts, also while the list is moving.
pub(super) fn steady() -> Option<impl IntoElement> {
    engine::mobile().then(|| {
        sensor(|_, _, phase, _, _| {
            if phase == DispatchPhase::Capture {
                HAND.with_borrow_mut(|h| h.aim = Aim::Press);
            }
        })
    })
}

/// Another colour under the mouse, and under a finger for as long as it is there.
pub(super) trait Hot {
    /// It goes before the children, and after the round corners.
    fn hot(self, colour: Rgba) -> Self;
    /// The same, but only for a finger.
    fn touched(self, colour: Rgba) -> Self;
}

impl Hot for Stateful<gpui::Div> {
    fn hot(self, colour: Rgba) -> Self {
        self.hover(move |s| s.bg(colour)).touched(colour)
    }

    fn touched(mut self, colour: Rgba) -> Self {
        let corners = self.style().corner_radii.clone();
        self.children(engine::mobile().then(|| {
            super::motion::over("press", gpui::div().absolute().inset_0(), move |t| {
                let mut shade = gpui::div().size_full().bg(colour.opacity(t));
                shade.style().corner_radii = corners;
                shade.into_any_element()
            })
        }))
    }
}

/// Lets a finger that starts on `area` move something instead of the page. `on` hears where it is and whether it let go.
pub(super) fn drag<T: 'static>(area: &Rc<Cell<Bounds<Pixels>>>, cx: &Context<T>, on: impl Fn(&mut T, Point<Pixels>, bool, &mut Context<T>) + 'static) -> impl IntoElement {
    let (view, area) = (cx.weak_entity(), area.clone());
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            window.on_mouse_event(move |e: &TouchDragEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || !area.get().contains(&e.start_position) {
                    return;
                }
                if e.phase == TouchPhase::Started {
                    window.prevent_default();
                }
                cx.stop_propagation();
                let done = matches!(e.phase, TouchPhase::Ended | TouchPhase::Cancelled);
                view.update(cx, |this, cx| on(this, e.position, done, cx)).ok();
            });
        },
    )
    .absolute()
    .size_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_on_a_moving_list_only_stops_it() {
        let (mut hand, now) = (Hand::default(), Instant::now());
        hand.lands(now);
        assert_eq!(hand.aim, Aim::Press);
        hand.scrolls(TouchPhase::Started, 9., now);
        hand.scrolls(TouchPhase::Ended, 0., now);
        hand.scrolls(TouchPhase::Moved, 30., now);
        hand.moved = Some(now);
        hand.scrolls(TouchPhase::Started, 0., now);
        hand.scrolls(TouchPhase::Cancelled, 0., now);
        hand.lands(now);
        assert_eq!(hand.aim, Aim::Stop);
        hand.scrolls(TouchPhase::Started, 9., now);
        assert_eq!(hand.aim, Aim::Press, "it goes on scrolling");
        hand.lands(now + CATCH);
        assert_eq!(hand.aim, Aim::Press, "the next tap counts again");
    }

    #[test]
    fn a_tap_counts_when_the_list_was_about_to_stop() {
        let (mut hand, now) = (Hand::default(), Instant::now());
        hand.moved = Some(now);
        hand.scrolls(TouchPhase::Moved, 0.6, now);
        hand.scrolls(TouchPhase::Started, 0., now);
        hand.scrolls(TouchPhase::Cancelled, 0., now);
        hand.lands(now);
        assert_eq!(hand.aim, Aim::Press);
        hand.scrolls(TouchPhase::Moved, 30., now);
        hand.scrolls(TouchPhase::Started, 0., now);
        hand.scrolls(TouchPhase::Ended, 0., now);
        hand.lands(now);
        assert_eq!(hand.aim, Aim::Press, "the same finger that stopped it was lifted already");
        let later = now + STANDS;
        hand.scrolls(TouchPhase::Moved, 30., later);
        hand.scrolls(TouchPhase::Started, 0., later);
        hand.scrolls(TouchPhase::Cancelled, 0., later);
        hand.lands(later);
        assert_eq!(hand.aim, Aim::Press, "it stood at its end");
    }
}
