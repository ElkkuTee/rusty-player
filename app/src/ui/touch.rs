//! What a finger can do that a mouse cannot, and the other way round.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Bounds, Context, DispatchPhase, IntoElement, LongPressEvent, MouseButton, MouseDownEvent, Pixels, PlatformInput, Point, Styled, TouchDragEvent, TouchPhase, canvas,
};

/// A long press opens the same menu as a right click.
pub(super) fn menus() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|e: &LongPressEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || e.phase != TouchPhase::Started {
                    return;
                }
                window.prevent_default();
                cx.stop_propagation();
                let position = e.position;
                window.defer(cx, move |window, cx| {
                    let press = MouseDownEvent { button: MouseButton::Right, position, click_count: 1, ..Default::default() };
                    window.dispatch_event(PlatformInput::MouseDown(press), cx);
                });
            });
        },
    )
    .absolute()
    .size_0()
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
