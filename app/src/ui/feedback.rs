//! The box where people write what they think of the app.
use gpui::{Context, Div, Focusable, FontWeight, MouseButton, SharedString, Stateful, Window, div, prelude::*};

use super::dialog::{Dialog, button};
use super::shell::Shell;
use super::zoom::px;
use super::{Model, label, theme};
use engine::backend::Request;
use engine::feedback::{MOST_LETTERS, Refused, is_open, minutes, minutes_left};

const BOX_H: f32 = 160.;
/// How close to the limit the number of letters shows.
const NEAR_LIMIT: usize = 100;

#[derive(Default, PartialEq)]
pub(super) enum State {
    #[default]
    Ready,
    Sending,
    Refused(SharedString),
}

impl Model {
    fn feedback_wait(&self) -> Option<u32> {
        minutes_left(self.prefs.feedback_at, engine::now_ms())
    }

    fn send_feedback(&mut self) {
        let text = self.prefs.feedback_draft.trim();
        if text.is_empty() || self.feedback == State::Sending || self.feedback_wait().is_some() {
            return;
        }
        self.request(Request::Feedback(text.to_owned()));
        self.feedback = State::Sending;
        // What was written is still there if the app closes before it is sent.
        self.prefs.save();
    }

    pub(super) fn feedback_sent(&mut self, answer: Result<(), Refused>) {
        let (state, news) = match answer {
            Ok(()) => {
                self.prefs.feedback_at = engine::now_ms();
                self.prefs.feedback_draft.clear();
                self.prefs.save();
                (State::Ready, "Thanks! Your feedback is sent")
            }
            Err(Refused::Later(wait)) => {
                let wait = minutes(wait.as_secs_f64());
                (State::Refused(format!("Your internet connection has sent enough for now. Try again in {wait} min").into()), "Your feedback isn't sent yet. The text is saved")
            }
            Err(Refused::Failed) => (State::Refused("Couldn't send it. Check your internet and try again".into()), "Your feedback isn't sent yet. The text is saved"),
        };
        (self.feedback, self.feedback_news) = (state, Some(news));
    }
}

impl Shell {
    pub(super) fn open_feedback(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (draft, writes) = {
            let m = self.model.read(cx);
            (m.prefs.feedback_draft.clone(), m.feedback != State::Sending && m.feedback_wait().is_none())
        };
        self.feedback.update(cx, |f, cx| f.set_text(&draft, cx));
        // On a phone the keyboard waits for a tap on the box.
        if writes && !engine::mobile() {
            let focus = self.feedback.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
        self.dialog_seq += 1;
        self.dialog = Some(Dialog::Feedback);
        self.menu = None;
        cx.notify();
    }

    pub(super) fn feedback_typed(&mut self, text: String, cx: &mut Context<Self>) {
        self.model.update(cx, |m, _| m.prefs.feedback_draft = text);
        cx.notify();
    }

    pub(super) fn send_feedback(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            m.send_feedback();
            cx.notify();
        });
    }

    /// Someone who closed the box hears how it went.
    pub(super) fn tell_feedback(&mut self, cx: &mut Context<Self>) {
        if self.model.read(cx).feedback_news.is_none() {
            return;
        }
        let sees = matches!(self.dialog, Some(Dialog::Feedback));
        self.model.update(cx, |m, cx| {
            if let Some(news) = m.feedback_news.take().filter(|_| !sees) {
                m.show_notice(news.into(), cx);
            }
        });
    }

    pub(super) fn feedback_card(&self, card: Stateful<Div>, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let m = self.model.read(cx);
        let title = |text: &'static str| label(text, 22., FontWeight::BOLD, theme::text());
        let says = |text: SharedString, ink| label(text, 14., FontWeight::NORMAL, ink);
        let buttons = || div().flex().justify_end().items_center().gap(px(8.));
        let close = |primary| button("d-cancel", if primary { "Close" } else { "Cancel" }, primary).on_click(cx.listener(|this, _, _, cx| this.close_dialog(cx)));
        if m.feedback == State::Sending {
            return card.child(title("Sending…")).child(says("This can take a minute. You can close this.".into(), theme::soft())).child(buttons().child(close(true)));
        }
        if let Some(wait) = m.feedback_wait() {
            return card
                .debug_selector(|| "feedback-thanks".into())
                .child(title("Thanks!"))
                .child(says(format!("You can send more in {wait} min.").into(), theme::soft()))
                .child(buttons().child(close(true)));
        }
        let focus = self.feedback.read(cx).focus_handle(cx);
        let ring = if focus.is_focused(window) { theme::text() } else { theme::track() };
        let (letters, empty) = (m.prefs.feedback_draft.chars().count(), m.prefs.feedback_draft.trim().is_empty());
        let field = div()
            .id("feedback-text")
            .debug_selector(|| "feedback-text".into())
            .h(px(BOX_H))
            .flex_none()
            .p(px(12.))
            .rounded(px(10.))
            .bg(theme::raised())
            .border_1()
            .border_color(ring)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&focus, cx))
            .child(self.feedback.clone());
        let left = (letters + NEAR_LIMIT >= MOST_LETTERS).then(|| label(format!("{letters} of {MOST_LETTERS}"), 13., FontWeight::NORMAL, theme::text_2()));
        let send = button("d-send", "Send", true)
            .debug_selector(|| "d-send".into())
            .when(empty, |d| d.opacity(0.4).cursor_default())
            .on_click(cx.listener(|this, _, _, cx| this.send_feedback(cx)));
        let refused = match &m.feedback {
            State::Refused(why) => Some(says(why.clone(), theme::text()).debug_selector(|| "feedback-refused".into())),
            _ => None,
        };
        card.child(title("Send feedback"))
            .child(field)
            .children(refused)
            .child(label("Sends your text, the app version and your type of device.", 13., FontWeight::NORMAL, theme::text_2()))
            .child(buttons().children(left).child(div().flex_1()).child(close(false)).child(send))
    }

    pub(super) fn takes_feedback() -> bool {
        is_open()
    }
}
