//! The layouts of the app. A layout says how much room a page has, and puts the ready parts in their places.
//! For a new one, add a file here, a line in `engine::look::Layout` and a line in `of`. The tests run through that list.
use std::cell::Cell;

use gpui::{AnyElement, Context, Window};

use super::hand::Dock;
use super::shell::Shell;
use super::theme::Skin;
pub(super) use engine::look::Layout as Kind;

mod calm;
mod glass;
mod library;
pub(super) mod parts;
mod stage;
mod tiles;

/// What a layout keeps for itself around a page.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) struct Frame {
    pub left: f32,
    pub right: f32,
    pub above: f32,
    pub below: f32,
    /// A page begins below this, and scrolls behind it.
    pub top: f32,
    pub floor: f32,
    pub page_x: f32,
}

/// What there is to show, and how much room for it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct See {
    pub wide: f32,
    pub tall: f32,
    /// The library that slides open beside the page.
    pub shelf: bool,
    pub side: bool,
    /// The list of the next songs is not put away.
    pub next: bool,
    pub blocks: bool,
    pub menu: bool,
    pub player: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum HomeStyle {
    Cards,
    Glass,
    Blocks,
}

/// How the player looks in a layout.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum BarStyle {
    Pill,
    Card,
    Docked,
    Column,
    Block,
}

pub(super) trait Layout: Sync {
    /// In a window that is smaller than this, Calm takes over. On a phone every layout fits.
    fn least(&self) -> f32 {
        0.
    }
    fn skin(&self) -> Skin;
    fn frame(&self, see: &See) -> Frame;
    fn home(&self) -> HomeStyle;
    fn bar(&self) -> BarStyle;
    /// How the bottom of a phone looks.
    fn dock(&self) -> Dock;
    /// The next songs are always there, or have a page. If not, they slide open.
    fn shows_next(&self) -> bool {
        false
    }
    fn arrange(&self, shell: &mut Shell, main: AnyElement, see: &See, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement;
}

pub(super) fn of(kind: Kind) -> &'static dyn Layout {
    match kind {
        Kind::Calm => &calm::Calm,
        Kind::Library => &library::Library,
        Kind::Stage => &stage::Stage,
        Kind::Glass => &glass::Glass,
        Kind::Tiles => &tiles::Tiles,
    }
}

thread_local! {
    static NOW: Cell<Kind> = const { Cell::new(Kind::Calm) };
}

pub(super) fn now() -> &'static dyn Layout {
    of(kind())
}

pub(super) fn kind() -> Kind {
    NOW.get()
}

/// The devices and the playlists for a song open in a card over the page. In a window, Liquid glass opens them in its own panels.
pub(super) fn floats() -> bool {
    super::room::phone() || kind() != Kind::Glass
}

/// Whether the Library layout has room for the next songs beside a page.
pub(super) fn next_fits() -> bool {
    let room = super::room::now();
    library::fits(room.wide - room.covered.1 - room.covered.3)
}

/// The next songs are in sight, or have their own page.
pub(super) fn shows_next() -> bool {
    !super::room::phone() && now().shows_next()
}

pub(super) fn show(kind: Kind, wide: f32) {
    let kind = if !super::room::phone() && wide < of(kind).least() { Kind::Calm } else { kind };
    NOW.set(kind);
    super::theme::wear(of(kind).skin());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_layout_leaves_enough_room_for_a_page() {
        for &kind in Kind::ALL {
            let layout = of(kind);
            for wide in [layout.least().max(900.), 1100., 1280., 1920.] {
                for panel in [false, true] {
                    let see = See { wide, tall: 640., shelf: false, side: panel, next: panel, blocks: false, menu: true, player: true };
                    let f = layout.frame(&see);
                    let room = wide - f.left - f.right - 2. * f.page_x;
                    assert!(room >= 400., "{kind:?} at {wide} with the panel {panel}: only {room}");
                }
            }
        }
    }
}
