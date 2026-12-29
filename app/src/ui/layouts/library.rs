//! Library: your playlists on the left and the next songs on the right, always in sight.
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, prelude::*};

use super::super::hand::Dock;
use super::super::player_bar::BAR_H;
use super::super::shell::Shell;
use super::super::theme::{self, Skin};
use super::super::zoom::px;
use super::parts::{Middle, TOP, framed};
use super::{BarStyle, Frame, HomeStyle, Layout, See};

const LIST_W: f32 = 248.;
const NEXT_W: f32 = 296.;
const AROUND: f32 = 16.;
/// A page needs this much, or the next songs get a page of their own.
const PAGE_LEAST: f32 = 500.;

pub(super) struct Library;

fn beside(see: &See) -> bool {
    see.next && see.player && fits(see.wide)
}

/// Whether the next songs fit beside a page.
pub(super) fn fits(wide: f32) -> bool {
    wide - LIST_W - NEXT_W - AROUND >= PAGE_LEAST
}

impl Layout for Library {
    fn least(&self) -> f32 {
        LIST_W + PAGE_LEAST
    }

    fn skin(&self) -> Skin {
        Skin { glass: false, card: 18., panel: 20., row: 10., title: 32. }
    }

    fn frame(&self, see: &See) -> Frame {
        Frame {
            left: if see.menu { LIST_W } else { 0. },
            right: if beside(see) { NEXT_W + AROUND } else { 0. },
            above: TOP,
            below: if see.player { BAR_H } else { 0. },
            top: 12.,
            floor: 0.,
            page_x: 32.,
        }
    }

    fn home(&self) -> HomeStyle {
        HomeStyle::Cards
    }

    fn bar(&self) -> BarStyle {
        BarStyle::Docked
    }

    fn dock(&self) -> Dock {
        Dock::Bar
    }

    fn shows_next(&self) -> bool {
        true
    }

    fn arrange(&self, shell: &mut Shell, main: AnyElement, see: &See, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
        let frame = self.frame(see);
        let low = frame.below;
        let list = see.menu.then(|| {
            div()
                .debug_selector(|| "menu".into())
                .w(px(LIST_W))
                .h_full()
                .flex_none()
                .pt(px(TOP + 8.))
                .pb(px(low))
                .border_r_1()
                .border_color(theme::line())
                .child(shell.list_column(cx))
        });
        let next = beside(see).then(|| {
            let panel = theme::pane(div(), 20.).debug_selector(|| "next".into()).w(px(NEXT_W)).h_full().overflow_hidden().child(shell.next.clone());
            div().h_full().flex_none().pt(px(TOP)).pb(px(low + 24.)).pr(px(AROUND)).occlude().child(panel)
        });
        let player = see.player.then(|| div().absolute().bottom_0().left_0().right_0().child(shell.player_part().w_full()));
        div()
            .relative()
            .size_full()
            .flex()
            .children(list)
            .child(framed(main, &frame))
            .children(next)
            .child(shell.top_row(Middle::Search, see, window, cx))
            .children(player)
            .child(shell.cards_over(px(AROUND), px(AROUND), px(low + AROUND), window, cx))
            .into_any_element()
    }
}
