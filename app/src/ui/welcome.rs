use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, SharedString, Stateful, Styled, div, img, prelude::*};

use super::shell::Shell;
use super::zoom::px;
use super::{Model, label, theme};

const LOGO: f32 = 96.;
const WIDE: f32 = 320.;

/// One thing to say and at most two ways on, in the middle of the window.
fn door(title: &'static str, words: Option<&'static str>, ways: [Stateful<gpui::Div>; 2]) -> AnyElement {
    let [first, second] = ways.map(|way| way.w_full().min_h(px(52.)).rounded(px(26.)));
    div()
        .debug_selector(|| "welcome".into())
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px(px(24.))
        .child(img("brand/logo.png").size(px(LOGO)).flex_none())
        .child(label(title, 32., FontWeight::BOLD, theme::text()).pt(px(20.)).text_center())
        .children(words.map(|words| label(words, 15., FontWeight::NORMAL, theme::soft()).max_w(px(WIDE)).pt(px(8.)).text_center()))
        .child(div().w_full().max_w(px(WIDE)).pt(px(32.)).flex().flex_col().gap(px(10.)).child(first).child(second))
        .into_any_element()
}

impl Shell {
    fn way(&self, id: &'static str, text: impl Into<SharedString>, primary: bool, go: fn(&mut Model), cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let way = if primary { super::setup::button(id, text, true) } else { super::setup::quiet_button(id, text) };
        way.debug_selector(move || id.into()).on_click(cx.listener(move |this, _, _, cx| {
            this.model.update(cx, |m, cx| {
                go(m);
                cx.notify();
            })
        }))
    }

    pub(super) fn welcome_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ways = [
            self.way("welcome-sign-in", "Sign in with Spotify", true, Model::begin_spotify, cx),
            self.way("welcome-without", "Continue without signing in", false, Model::go_without_spotify, cx),
        ];
        door("Rusty Player", None, ways)
    }

    pub(super) fn needs_premium_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ways = [
            self.way("premium-without", "Continue with my files", true, Model::go_without_spotify, cx),
            self.way("premium-again", "Use another account", false, Model::begin_spotify, cx),
        ];
        door(crate::jam::auth::NEEDS_PREMIUM, Some("This account is on the free plan. You can still play your own files."), ways)
    }
}
