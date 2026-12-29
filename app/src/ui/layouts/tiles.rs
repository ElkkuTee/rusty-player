//! Tiles: Home is made of blocks that can swap places. The next songs and the player have a block of their own.
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, prelude::*};

use super::super::hand::Dock;
use super::super::shell::{EDGE, Shell};
use super::super::theme::{self, Skin};
use super::super::zoom::px;
use super::parts::{Middle, Spot, TOP, framed};
use super::{BarStyle, Frame, HomeStyle, Layout, See};

const NEXT_W: f32 = 320.;
const PLAYER_H: f32 = 244.;
pub(super) const SPOTS: [Spot; 4] = [Spot::Home, Spot::Drift, Spot::Library, Spot::Settings];

pub(super) struct Tiles;

impl Layout for Tiles {
    fn least(&self) -> f32 {
        960.
    }

    fn skin(&self) -> Skin {
        Skin { glass: false, card: 18., panel: 18., row: 10., title: 32. }
    }

    fn frame(&self, see: &See) -> Frame {
        let right = if see.player { NEXT_W + EDGE } else { 0. };
        // The blocks fill the page to its edges.
        let (top, page_x) = if see.blocks { (0., EDGE) } else { (12., 32.) };
        Frame { left: 0., right, above: TOP + 8., below: EDGE, top, floor: 0., page_x }
    }

    fn home(&self) -> HomeStyle {
        HomeStyle::Blocks
    }

    fn bar(&self) -> BarStyle {
        BarStyle::Block
    }

    fn dock(&self) -> Dock {
        Dock::Blocks
    }

    fn shows_next(&self) -> bool {
        true
    }

    fn arrange(&self, shell: &mut Shell, main: AnyElement, see: &See, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
        let frame = self.frame(see);
        let right = see.player.then(|| {
            let next = theme::pane(div(), 18.).debug_selector(|| "next".into()).flex_1().min_h_0().w_full().overflow_hidden().child(shell.next.clone());
            div()
                .w(px(NEXT_W + EDGE))
                .h_full()
                .flex_none()
                .pt(px(TOP + 8.))
                .pr(px(EDGE))
                .pb(px(EDGE))
                .flex()
                .flex_col()
                .gap(px(EDGE))
                .occlude()
                .child(next)
                .child(shell.player_part().w_full().h(px(PLAYER_H)).flex_none())
        });
        div()
            .relative()
            .size_full()
            .flex()
            .child(framed(main, &frame))
            .children(right)
            .child(shell.top_row(Middle::Tabs(&SPOTS, 0.), see, window, cx))
            .child(shell.cards_over(px(see.wide - NEXT_W - EDGE), px(EDGE), px(PLAYER_H + 2. * EDGE), window, cx))
            .into_any_element()
    }
}
