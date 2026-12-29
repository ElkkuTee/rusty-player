//! Liquid glass: the look of version 2. A round rail, and a player that floats over the page.
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, prelude::*};

use super::super::hand::Dock;
use super::super::library::drawer;
use super::super::shell::{EDGE, GAP, LIB_W, RAIL_W, SIDE_W, Shell};
use super::super::theme::Skin;
use super::super::zoom::px;
use super::parts::TOP;
use super::{BarStyle, Frame, HomeStyle, Layout, See};

const PLAYER_BOTTOM: f32 = 16.;
const FLOOR: f32 = 112.;

pub(super) struct Glass;

fn slot(open: bool, wide: f32) -> f32 {
    if open { wide + EDGE } else { 0. }
}

/// The player is as wide as the page and what is open beside it, but never a thin line.
fn player_w(room: f32) -> f32 {
    (room * 0.855).max((room - 2. * EDGE).min(880.)).min(1240.)
}

impl Layout for Glass {
    fn skin(&self) -> Skin {
        Skin { glass: true, card: 28., panel: 34., row: 14., title: 40. }
    }

    fn frame(&self, see: &See) -> Frame {
        Frame { left: if see.menu { EDGE + RAIL_W + GAP } else { 0. } + slot(see.shelf, LIB_W), right: slot(see.side, SIDE_W), above: 0., below: 0., top: TOP, floor: FLOOR, page_x: 24. }
    }

    fn home(&self) -> HomeStyle {
        HomeStyle::Glass
    }

    fn bar(&self) -> BarStyle {
        BarStyle::Pill
    }

    fn dock(&self) -> Dock {
        Dock::Pills
    }

    fn arrange(&self, shell: &mut Shell, main: AnyElement, see: &See, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
        let shelf = shell.shelf(see.shelf, window, cx);
        let rail = see.menu.then(|| shell.rail(cx).into_any_element());
        let add_card = shell.add_card(window, cx).into_any_element();
        let strip = shell.glass_strip(see.menu, window, cx).into_any_element();
        let frame = self.frame(see);
        let wide = player_w(see.wide - frame.left);
        let player = see.player.then(|| {
            let bar = shell.player_part().w(px(wide));
            div().absolute().bottom(px(PLAYER_BOTTOM)).left_0().right_0().flex().justify_center().child(bar)
        });
        let side = div().h_full().flex_none().pt(px(TOP)).pb(px(FLOOR)).occlude().child(shell.side.clone());
        let books = div()
            .h_full()
            .flex_none()
            .py(px(EDGE))
            .occlude()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().child(drawer("lib-w", shell.lib_open, LIB_W, shelf)))
            .child(div().w_0().min_w_full().flex_none().when(shell.lib_open, |d| d.pr(px(EDGE))).flex().flex_col().child(add_card));
        div()
            .relative()
            .size_full()
            .flex()
            .children(rail.map(|rail| div().h_full().flex_none().py(px(EDGE)).pl(px(EDGE)).pr(px(GAP)).occlude().child(rail)))
            .child(books)
            .child(div().relative().flex_1().min_w_0().h_full().flex().child(main).child(side).child(strip).children(player))
            .into_any_element()
    }
}
