//! A phone in the hand: what each layout keeps of the screen for the song and the buttons, and what is left for the page.
use std::cell::Cell;

use super::layouts::Frame;
use super::room::Room;

pub(super) const NAV: f32 = 60.;
pub(super) const MINI: f32 = 64.;
/// The playlists beside the page of the Library layout.
pub(super) const STRIP: f32 = 72.;
/// The buttons beside the page while the phone lies on its side.
pub(super) const POST: f32 = 72.;
pub(super) const EDGE: f32 = 12.;
pub(super) const GAP: f32 = 8.;
/// The round top of the page below a song. The page itself starts under it.
pub(super) const LIP: f32 = 24.;
/// Everything of a big song that is not its cover: the line, the buttons and the space around them.
const UNDER_COVER: f32 = 116.;
/// A page needs this much, or the song above it gets small.
const PAGE_LEAST: f32 = 280.;

/// How the bottom of the screen looks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Dock {
    /// One card that floats, with the song and the buttons in it.
    #[default]
    Card,
    /// The same from edge to edge, with the playlists beside the page.
    Bar,
    /// Only the buttons. The song is above the page.
    Buttons,
    /// A piece of glass for the song and one for the buttons.
    Pills,
    /// A block for every button.
    Blocks,
}

/// How the song shows while the big player is closed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Song {
    #[default]
    None,
    Row,
    /// Above the page, with all of its buttons.
    Big,
    /// One of the blocks on Home.
    Block,
    /// Beside the page, on a phone on its side.
    Side,
}

/// What there is to show.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) struct Held {
    pub song: bool,
    /// Home of the layout that is made of blocks.
    pub blocks: bool,
    /// The person made the song small, or needs the room for something else.
    pub small: bool,
    pub lists: bool,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) struct Hand {
    pub dock: Dock,
    pub song: Song,
    pub lists: bool,
    pub lying: bool,
    /// How big the cover of a big song is.
    pub cover: f32,
    pub frame: Frame,
}

thread_local! {
    static NOW: Cell<Hand> = const { Cell::new(Hand { dock: Dock::Card, song: Song::None, lists: false, lying: false, cover: 0., frame: Frame { left: 0., right: 0., above: 0., below: 0., top: 0., floor: 0., page_x: 0. } }) };
}

pub(super) fn now() -> Hand {
    NOW.get()
}

pub(super) fn take(hand: Hand) {
    NOW.set(hand);
}

pub(super) fn hold(dock: Dock, room: &Room, held: Held) -> Hand {
    let (above, right, below, left) = room.covered;
    let usual = Frame { left, right, top: above + EDGE, page_x: 16., ..Default::default() };
    if room.lying {
        // There the keyboard leaves so little that the buttons stay behind it.
        let song = if held.song { ((room.wide - left - right) * 0.36).clamp(230., 340.) } else { 0. };
        let frame = Frame { left: left + song, right: right + POST, floor: below.max(room.keys) + EDGE, ..usual };
        return Hand { dock, song: if held.song { Song::Side } else { Song::None }, lying: true, frame, ..Default::default() };
    }
    let cover = (room.tall * 0.21).clamp(96., 176.).floor();
    let big = above + 16. + cover + UNDER_COVER;
    let fits = room.tall - big - LIP - room.low - NAV >= PAGE_LEAST;
    let song = match dock {
        _ if !held.song => Song::None,
        Dock::Buttons if !held.small && fits => Song::Big,
        Dock::Blocks if held.blocks => Song::Block,
        _ => Song::Row,
    };
    let row = if song == Song::Row { MINI } else { 0. };
    let apart = if song == Song::Row { MINI + GAP } else { 0. };
    let foot = match dock {
        Dock::Card => GAP + row + NAV,
        Dock::Bar => row + NAV,
        Dock::Buttons => NAV,
        Dock::Pills | Dock::Blocks => EDGE + NAV + apart,
    };
    let lists = held.lists && dock == Dock::Bar;
    let head = match (dock, song) {
        (Dock::Buttons, Song::Big) => big + LIP,
        (Dock::Buttons, Song::Row) => above + GAP + MINI + LIP,
        _ => 0.,
    };
    let frame = Frame {
        left: left + if lists { STRIP } else { 0. },
        above: head,
        top: if head > 0. { GAP } else { usual.top },
        floor: room.low + foot + EDGE,
        ..usual
    };
    Hand { dock, song, lists, lying: false, cover, frame }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCKS: [Dock; 5] = [Dock::Card, Dock::Bar, Dock::Buttons, Dock::Pills, Dock::Blocks];

    fn room(wide: f32, tall: f32, covered: (f32, f32, f32, f32), keys: f32) -> Room {
        super::super::room::fit(wide, tall, covered, keys, true)
    }

    #[test]
    fn every_layout_leaves_enough_room_for_a_page() {
        for (wide, tall) in [(320., 568.), (360., 640.), (390., 844.), (411., 891.), (640., 360.), (891., 411.)] {
            for dock in DOCKS {
                for held in [Held { song: true, lists: true, ..Default::default() }, Held { song: true, small: true, ..Default::default() }, Held::default()] {
                    let hand = hold(dock, &room(wide, tall, (24., 0., 16., 0.), 0.), held);
                    let f = hand.frame;
                    let (w, h) = (wide - f.left - f.right - 2. * f.page_x, tall - f.above - f.top - f.floor);
                    assert!(w >= 210. && h >= 250., "{dock:?} at {wide} x {tall}, {:?}: {w} x {h}", hand.song);
                }
            }
        }
    }

    #[test]
    fn pages_stay_clear_of_the_system_and_the_song() {
        for dock in DOCKS {
            let at = |song: bool| hold(dock, &room(411., 891., (30., 0., 20., 0.), 0.), Held { song, small: true, ..Default::default() }).frame;
            let (bare, song) = (at(false), at(true));
            assert_eq!(bare.top, 42., "{dock:?}");
            assert!(bare.floor >= 20. + NAV + EDGE, "{dock:?}");
            let more = song.above + song.floor - bare.above - bare.floor;
            assert!(more >= MINI, "{dock:?} keeps no room for the song");
        }
    }

    #[test]
    fn everything_at_the_bottom_moves_above_the_keyboard() {
        let system = (30., 0., 20., 0.);
        for dock in DOCKS {
            let at = |keys: f32| hold(dock, &room(411., 891., system, keys), Held { song: true, small: true, ..Default::default() }).frame;
            assert_eq!(at(300.).floor - at(0.).floor, 280., "{dock:?}");
            assert_eq!((at(300.).top, at(300.).above), (at(0.).top, at(0.).above), "the rest of the page stays");
            assert_eq!(at(12.), at(0.), "while it still slides behind the system's buttons");
        }
        let lying = |keys: f32| hold(Dock::Card, &room(891., 411., system, keys), Held { song: true, ..Default::default() }).frame;
        assert_eq!((lying(0.).floor, lying(250.).floor), (32., 262.));
    }

    #[test]
    fn a_song_is_big_only_where_the_page_still_fits() {
        let held = Held { song: true, ..Default::default() };
        let song = |tall: f32| hold(Dock::Buttons, &room(390., tall, (24., 0., 24., 0.), 0.), held).song;
        assert_eq!((song(844.), song(560.)), (Song::Big, Song::Row));
        assert_eq!(hold(Dock::Blocks, &room(390., 844., (0., 0., 0., 0.), 0.), Held { blocks: true, ..held }).song, Song::Block);
    }
}
