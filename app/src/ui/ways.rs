//! The small menu of the shuffle button: the ways to mix a list.
use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, deferred, div, prelude::*};

use super::player_bar::{Open, PlayerBar};
use super::touch::Hot as _;
use super::zoom::px;
use super::{icon, label, theme};
use engine::look::Shuffle;

/// The mixed ways come first, and the plain one is last.
const WAYS: [Shuffle; 4] = [Shuffle::Fresh, Shuffle::Random, Shuffle::Rediscover, Shuffle::Order];

impl PlayerBar {
    fn way(&self, way: Shuffle, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let ink = if on { theme::accent() } else { theme::text() };
        div()
            .id(("way", way as usize))
            .debug_selector(move || format!("way-{}", way as usize))
            .min_h(px(if engine::mobile() { 60. } else { 44. }))
            .py(px(7.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(12.))
            .cursor_pointer()
            .hot(theme::key())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(label(way.name(), if super::room::phone() { 15. } else { 14. }, FontWeight::SEMIBOLD, ink))
                    .children(way.about().map(|about| label(about, if super::room::phone() { 13. } else { 12. }, FontWeight::NORMAL, theme::text_2()))),
            )
            .children(on.then(|| icon("check", 16., theme::accent())))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open = None;
                this.model.update(cx, |m, cx| {
                    m.pick_shuffle(way);
                    cx.notify();
                });
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn ways(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = self.model.read(cx).shuffle();
        WAYS.map(|w| self.way(w, w == now, cx)).into()
    }

    pub(super) fn shuffle_button(&self, wide: f32, id: &'static str, cx: &mut Context<Self>) -> gpui::Div {
        let (now, phone) = (self.model.read(cx).shuffle(), super::room::phone());
        let open = self.open == Some(Open::Shuffle);
        let ink = if now.mixes() || open { theme::accent() } else if phone { theme::soft() } else { theme::text_2() };
        let button = Self::button_of(wide, "shuffle", "shuffle", if phone { 20. } else { 18. }, ink)
            .debug_selector(move || id.into())
            .when(!open, |d| d.tooltip(super::tip(if now.mixes() { format!("Shuffle: {}", now.name()) } else { "Shuffle".into() })))
            .on_click(cx.listener(|this, e, _, cx| this.toggle_open(Open::Shuffle, e, cx)));
        let card = (open && !phone).then(|| {
            let card = theme::floating(div(), 20.)
                .debug_selector(|| "ways".into())
                .occlude()
                .w(px(208.))
                .p(px(8.))
                .flex()
                .flex_col()
                .children(self.ways(cx))
                .on_mouse_down_out(cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| this.close_open(e.position, cx)));
            let place = div().absolute().bottom(px(wide + 20.)).left(px(wide / 2. - 104.));
            deferred(place.child(super::menu::reveal(card, "ways-in", 8.))).with_priority(1)
        });
        div().relative().flex_none().child(button).children(card)
    }
}
