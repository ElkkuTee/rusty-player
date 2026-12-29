//! How much room the window has, and which layout fits it.

use std::cell::Cell;

use gpui::Window;

use super::zoom::unpx;

/// Below this width there is no space for the rail beside a page.
const PHONE_W: f32 = 600.;
/// A phone on its side is wide, but too low for the rail and the big player.
const LOW: f32 = 480.;
const EDGE: f32 = 12.;
pub(super) const NAV_H: f32 = 60.;
pub(super) const MINI_H: f32 = 64.;
pub(super) const NAV_GAP: f32 = 8.;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Room {
    pub phone: bool,
    /// On its side, a phone has the small player and the buttons next to each other.
    pub side_by_side: bool,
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

const DESKTOP: Room = Room { phone: false, side_by_side: false, covered: (0., 0., 0., 0.), keys: 0., low: 0., top: 0., floor: 0., page_x: 24., wide: 0., tall: 0. };

thread_local! {
    static NOW: Cell<Room> = const { Cell::new(DESKTOP) };
}

fn fit(wide: f32, tall: f32, covered: (f32, f32, f32, f32), keys: f32, song: bool, mobile: bool) -> Room {
    let (above, _, below, _) = covered;
    if !mobile {
        return Room { wide, tall, ..DESKTOP };
    }
    let side_by_side = wide >= PHONE_W && tall < LOW;
    let above_keys = below.max(keys);
    if wide >= PHONE_W && !side_by_side {
        return Room { covered, keys, low: above_keys, wide, tall, ..DESKTOP };
    }
    let phone = Room { phone: true, side_by_side, covered, keys, low: above_keys, top: above + EDGE, floor: 0., page_x: 16., wide, tall };
    if side_by_side {
        // There the keyboard leaves so little that the buttons stay behind it.
        return Room { low: below, floor: (below + EDGE + MINI_H + EDGE).max(keys + EDGE), ..phone };
    }
    Room { floor: above_keys + EDGE + NAV_H + if song { MINI_H + NAV_GAP } else { 0. } + EDGE, ..phone }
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

pub(super) fn measure(window: &Window, song: bool, mobile: bool) -> Room {
    let view = window.viewport_size();
    let (covered, keys) = covered(window);
    let room = fit(unpx(view.width), unpx(view.height), covered, keys, song, mobile);
    NOW.set(room);
    room
}

/// A layout decides how much room its pages have. What the system covers is outside of it.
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
            let room = fit(wide, tall, NONE, 0., true, true);
            assert!(room.phone && !room.side_by_side, "{wide} x {tall}");
        }
        for (wide, tall) in [(600., 960.), (800., 1280.), (1280., 800.)] {
            assert!(!fit(wide, tall, NONE, 0., true, true).phone, "{wide} x {tall}");
        }
        let lying = fit(891., 411., NONE, 0., true, true);
        assert!(lying.phone && lying.side_by_side);
        assert_eq!(lying.floor, 12. + MINI_H + 12.);
        assert_eq!(fit(500., 400., NONE, 0., true, false), Room { wide: 500., tall: 400., ..DESKTOP }, "Windows never changes");
    }

    #[test]
    fn pages_stay_clear_of_the_system_and_the_small_player() {
        let (bare, song) = (fit(411., 891., (30., 0., 20., 0.), 0., false, true), fit(411., 891., (30., 0., 20., 0.), 0., true, true));
        assert_eq!(bare.top, 42.);
        assert_eq!(bare.floor, 20. + 12. + NAV_H + 12.);
        assert_eq!(song.floor, bare.floor + MINI_H + NAV_GAP);
        assert_eq!(fit(1280., 800., (24., 0., 16., 0.), 0., true, true).covered.0, 24., "a tablet keeps clear of it on every side");
    }

    #[test]
    fn everything_at_the_bottom_moves_above_the_keyboard() {
        let system = (30., 0., 20., 0.);
        let (without, with) = (fit(411., 891., system, 0., true, true), fit(411., 891., system, 300., true, true));
        assert_eq!((without.low, with.low), (20., 300.));
        assert_eq!(with.floor - without.floor, 280.);
        assert_eq!((with.top, with.covered), (without.top, without.covered), "the rest of the page stays");
        assert_eq!(fit(411., 891., system, 12., true, true), Room { keys: 12., ..without }, "while it still slides behind the system's buttons");
        let (lying, typing) = (fit(891., 411., system, 0., true, true), fit(891., 411., system, 250., true, true));
        assert_eq!((typing.low, typing.floor), (lying.low, 262.), "on its side only the page makes room");
        assert_eq!(fit(1280., 800., system, 300., true, true).low, 300.);
    }
}
