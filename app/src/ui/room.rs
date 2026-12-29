//! How much room the window has, and which layout fits it.

use std::cell::Cell;

use gpui::Window;

use super::zoom::unpx;

/// Below this width there is no space for the rail beside a page.
const PHONE_W: f32 = 600.;
/// A phone on its side is wide, but too low for the rail and the big player.
const LOW: f32 = 480.;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Room {
    pub phone: bool,
    /// On its side, a phone has the song and the buttons beside the page.
    pub lying: bool,
    /// Covered by the status bar, a notch or the system's own buttons.
    pub covered: (f32, f32, f32, f32),
    /// How high the keyboard reaches. 0 while there is none.
    pub keys: f32,
    /// Where the buttons at the bottom may start: above the system's own and above the keyboard.
    pub low: f32,
    pub top: f32,
    pub floor: f32,
    pub page_x: f32,
    pub wide: f32,
    pub tall: f32,
}

const DESKTOP: Room = Room { phone: false, lying: false, covered: (0., 0., 0., 0.), keys: 0., low: 0., top: 0., floor: 0., page_x: 24., wide: 0., tall: 0. };

thread_local! {
    static NOW: Cell<Room> = const { Cell::new(DESKTOP) };
}

pub(super) fn fit(wide: f32, tall: f32, covered: (f32, f32, f32, f32), keys: f32, mobile: bool) -> Room {
    if !mobile {
        return Room { wide, tall, ..DESKTOP };
    }
    let lying = wide >= PHONE_W && tall < LOW;
    let below = covered.2;
    // On its side the keyboard leaves so little that the buttons stay behind it.
    let low = if lying { below } else { below.max(keys) };
    Room { phone: wide < PHONE_W || lying, lying, covered, keys, low, wide, tall, ..DESKTOP }
}

#[cfg(test)]
thread_local! {
    pub(super) static KEYS: Cell<f32> = const { Cell::new(0.) };
}

/// What the system covers, and how high the keyboard reaches.
fn covered(window: &Window) -> ((f32, f32, f32, f32), f32) {
    #[cfg(target_os = "android")]
    if let Some(c) = crate::android::covered() {
        let size = |pixels: i32| unpx(gpui::px(pixels as f32 / window.scale_factor()));
        return ((size(c.top), size(c.right), size(c.bottom), size(c.left)), size(c.keyboard));
    }
    let safe = window.insets().safe_area;
    #[cfg(test)]
    let keys = KEYS.get();
    #[cfg(not(test))]
    let keys = 0.;
    ((unpx(safe.top), unpx(safe.right), unpx(safe.bottom), unpx(safe.left)), keys)
}

pub(super) fn measure(window: &Window, mobile: bool) -> Room {
    let view = window.viewport_size();
    let (covered, keys) = covered(window);
    let room = fit(unpx(view.width), unpx(view.height), covered, keys, mobile);
    NOW.set(room);
    room
}

/// A layout decides how much room its pages have.
pub(super) fn frame(frame: &super::layouts::Frame) {
    NOW.set(Room { top: frame.top, floor: frame.floor, page_x: frame.page_x, ..NOW.get() });
}

pub(super) fn now() -> Room {
    NOW.get()
}

pub(super) fn phone() -> bool {
    NOW.get().phone
}

pub(super) fn top() -> f32 {
    NOW.get().top
}

pub(super) fn floor() -> f32 {
    NOW.get().floor
}

pub(super) fn page_x() -> f32 {
    NOW.get().page_x
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: (f32, f32, f32, f32) = (0., 0., 0., 0.);

    #[test]
    fn phones_get_the_bottom_bar_and_tablets_the_rail() {
        for (wide, tall) in [(320., 568.), (360., 640.), (411., 891.), (480., 1040.)] {
            let room = fit(wide, tall, NONE, 0., true);
            assert!(room.phone && !room.lying, "{wide} x {tall}");
        }
        for (wide, tall) in [(600., 960.), (800., 1280.), (1280., 800.)] {
            assert!(!fit(wide, tall, NONE, 0., true).phone, "{wide} x {tall}");
        }
        let lying = fit(891., 411., NONE, 0., true);
        assert!(lying.phone && lying.lying);
        assert_eq!(fit(500., 400., NONE, 0., false), Room { wide: 500., tall: 400., ..DESKTOP }, "Windows never changes");
        assert_eq!(fit(1280., 800., (24., 0., 16., 0.), 0., true).covered.0, 24., "a tablet keeps clear of it on every side");
    }

    #[test]
    fn the_buttons_move_above_the_keyboard() {
        let system = (30., 0., 20., 0.);
        let low = |wide: f32, tall: f32, keys: f32| fit(wide, tall, system, keys, true).low;
        assert_eq!((low(411., 891., 0.), low(411., 891., 12.), low(411., 891., 300.)), (20., 20., 300.));
        assert_eq!(low(891., 411., 250.), 20., "on its side only the page makes room");
        assert_eq!(low(1280., 800., 300.), 300.);
    }
}
