//! Calm: a few big places, and the player in one card below them.
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, prelude::*};

use super::super::hand::Dock;
use super::super::player_bar::BAR_H;
use super::super::shell::{EDGE, SIDE_W, Shell};
use super::super::theme::Skin;
use super::super::zoom::px;
use super::parts::{Middle, Spot, TOP, framed};
use super::{BarStyle, Frame, HomeStyle, Layout, See};

const MENU_W: f32 = 88.;
const AROUND: f32 = 16.;

pub(super) struct Calm;

impl Layout for Calm {
    fn skin(&self) -> Skin {
        Skin { glass: false, card: 18., panel: 20., row: 10., title: 32. }
    }

    fn frame(&self, see: &See) -> Frame {
        let below = if see.player { BAR_H + 2. * AROUND - 4. } else { 0. };
        Frame { left: if see.menu { MENU_W } else { 0. }, right: if see.side { SIDE_W + EDGE } else { 0. }, above: TOP, below, top: 12., floor: 0., page_x: 32. }
    }

    fn home(&self) -> HomeStyle {
        HomeStyle::Cards
    }

    fn bar(&self) -> BarStyle {
        BarStyle::Card
    }

    fn dock(&self) -> Dock {
        Dock::Card
    }

    fn arrange(&self, shell: &mut Shell, main: AnyElement, see: &See, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
        let frame = self.frame(see);
        let low = frame.below;
        let menu = see.menu.then(|| {
            let places: Vec<_> = [Spot::Home, Spot::Drift, Spot::Library].into_iter().filter(|&s| shell.leads_to(s, cx)).collect();
            let places: Vec<_> = places.into_iter().map(|s| shell.tall_button(s, cx)).collect();
            div()
                .debug_selector(|| "menu".into())
                .w(px(MENU_W))
                .h_full()
                .flex_none()
                .pt(px(TOP + 8.))
                .pb(px(low + 8.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .children(places)
                .child(div().flex_1())
                .child(shell.tall_button(Spot::Settings, cx))
        });
        let side = div().h_full().flex_none().pt(px(TOP)).pb(px(low)).occlude().child(shell.side.clone());
        let player = see.player.then(|| div().absolute().bottom(px(AROUND)).left(px(AROUND)).right(px(AROUND)).child(shell.player_part().w_full()));
        div()
            .relative()
            .size_full()
            .flex()
            .children(menu)
            .child(framed(main, &frame))
            .child(side)
            .child(shell.top_row(Middle::Search, see, window, cx))
            .children(player)
            .child(shell.cards_over(px(AROUND), px(AROUND), px(low), window, cx))
            .into_any_element()
    }
}
