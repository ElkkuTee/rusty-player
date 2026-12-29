//! Stage: the song stays big on the left, and every page opens beside it.
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div};

use super::super::hand::Dock;
use super::super::shell::Shell;
use super::super::theme::{self, Skin};
use super::super::zoom::px;
use super::parts::{Middle, Spot, TOP, framed};
use super::{BarStyle, Frame, HomeStyle, Layout, See};

const SONG_W: f32 = 440.;
/// In a small window the page needs its room more than the cover does.
const SONG_LEAST: f32 = 360.;
const PAGE_LEAST: f32 = 700.;
pub(super) const SPOTS: [Spot; 5] = [Spot::NextUp, Spot::Home, Spot::Drift, Spot::Library, Spot::Settings];

pub(super) struct Stage;

fn song_w(wide: f32) -> f32 {
    (wide - PAGE_LEAST).clamp(SONG_LEAST, SONG_W)
}

impl Layout for Stage {
    fn least(&self) -> f32 {
        SONG_LEAST + 680.
    }

    fn skin(&self) -> Skin {
        Skin { glass: false, card: 18., panel: 20., row: 10., title: 32. }
    }

    fn frame(&self, see: &See) -> Frame {
        Frame { left: if see.player { song_w(see.wide) } else { 0. }, right: 0., above: TOP, below: 0., top: 12., floor: 0., page_x: 32. }
    }

    fn home(&self) -> HomeStyle {
        HomeStyle::Cards
    }

    fn bar(&self) -> BarStyle {
        BarStyle::Column
    }

    fn dock(&self) -> Dock {
        Dock::Buttons
    }

    fn shows_next(&self) -> bool {
        true
    }

    fn arrange(&self, shell: &mut Shell, main: AnyElement, see: &See, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
        let frame = self.frame(see);
        let left = frame.left;
        let song = see.player.then(|| {
            div().w(px(left)).h_full().flex_none().pt(px(TOP)).border_r_1().border_color(theme::line()).child(shell.player_part().size_full())
        });
        div()
            .relative()
            .size_full()
            .flex()
            .children(song)
            .child(framed(main, &frame))
            .child(shell.top_row(Middle::Tabs(&SPOTS, left), see, window, cx))
            .child(shell.cards_over(px(24.), px(see.wide - left + 24.), px(80.), window, cx))
            .into_any_element()
    }
}
