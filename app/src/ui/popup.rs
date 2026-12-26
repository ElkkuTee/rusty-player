use std::time::Duration;

use gpui::{
    AnimationExt, AnyElement, App, Bounds, Context, Entity, FontWeight, IntoElement, ParentElement, Pixels, Render, Size, Styled, Task, Window, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, div, point, prelude::*, relative, size,
};

use super::overlay::{native, show_app, window_of};
use super::player_bar::PlayerBar;
use super::zoom::px;
use super::{Model, art, icon, label, theme};
use crate::look::{Place, PopupStyle};

const MARGIN: f32 = 16.;
const EDGE: f32 = 16.;
const SLIDE: f32 = 14.;
const ARRIVE: Duration = Duration::from_millis(260);
const LEAVE: Duration = Duration::from_millis(180);
const KEYS_STAY: Duration = Duration::from_millis(1800);
const LOOK_AGAIN: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Say {
    Song,
    Test,
    Volume,
    Liked(bool),
}

#[derive(Default)]
pub struct Waiting {
    pub(super) say: Option<Say>,
    opening: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Shape {
    wide: f32,
    high: f32,
    round: f32,
}

const CARD: Shape = Shape { wide: 336., high: 84., round: 24. };
const SLIM: Shape = Shape { wide: 288., high: 54., round: 27. };
const LEVEL: Shape = Shape { wide: 232., high: 48., round: 24. };

fn shape(say: Say, style: PopupStyle) -> Shape {
    match (say, style) {
        (Say::Volume, _) => LEVEL,
        (Say::Song | Say::Test, PopupStyle::Card) => CARD,
        _ => SLIM,
    }
}

fn is_low(place: Place) -> bool {
    matches!(place, Place::BottomLeft | Place::BottomMiddle | Place::BottomRight)
}

fn spot(place: Place, size: Size<Pixels>, area: Bounds<Pixels>, inset: Pixels) -> Bounds<Pixels> {
    let x = match place {
        Place::TopLeft | Place::BottomLeft => area.left() + inset,
        Place::TopMiddle | Place::BottomMiddle => area.center().x - size.width / 2.,
        Place::TopRight | Place::BottomRight => area.right() - size.width - inset,
    };
    let y = if is_low(place) { area.bottom() - size.height - inset } else { area.top() + inset };
    Bounds { origin: point(x, y), size }
}

impl Model {
    pub(super) fn tell(&mut self, say: Say) {
        let wanted = match say {
            Say::Test => true,
            _ if self.window_active => false,
            Say::Song => self.prefs.notify_track_change && self.front().is_some_and(|i| !i.name().is_empty()),
            Say::Volume | Say::Liked(_) => self.prefs.popup.keys,
        };
        if wanted {
            self.popup.say = Some(say);
        }
    }
}

pub(super) fn follow(model: &Entity<Model>, cx: &mut App) {
    cx.observe(model, |model, cx| {
        if model.read(cx).popup.opening {
            return;
        }
        if let Some(say) = model.update(cx, |m, _| m.popup.say.take()) {
            show(&model, say, cx);
        }
    })
    .detach();
}

fn show(model: &Entity<Model>, say: Say, cx: &mut App) {
    if say != Say::Test && !cfg!(test) && crate::system::screen_is_taken() {
        return;
    }
    let set = model.read(cx).prefs.popup.clone();
    let (shape, place) = (shape(say, set.style), set.place);
    let stay = if matches!(say, Say::Song | Say::Test) { Duration::from_secs(u64::from(set.seconds())) } else { KEYS_STAY };
    if let Some(open) = window_of::<Popup>(cx) {
        let kept = open.update(cx, |popup, window, cx| {
            let same = popup.shape == shape && popup.place == place;
            if same {
                popup.say = say;
                popup.stay(stay, window, cx);
            } else {
                window.remove_window();
            }
            same
        });
        if kept.unwrap_or(false) {
            return;
        }
    }
    let area = cx.primary_display().map(|d| d.visible_bounds()).unwrap_or_default();
    let bounds = spot(place, size(px(shape.wide + 2. * MARGIN), px(shape.high + 2. * MARGIN)), area, px(EDGE - MARGIN));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        display_id: cx.primary_display().map(|d| d.id()),
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    model.update(cx, |m, _| m.popup.opening = true);
    let shown = model.clone();
    let opening = cx.open_window(options, move |window, cx| {
        native::float(window, bounds, cx);
        cx.new(|cx| {
            let mut popup = Popup::new(shown, say, shape, place, cx);
            popup.stay(stay, window, cx);
            popup
        })
    });
    let model = model.clone();
    cx.spawn(async move |cx| {
        let _ = opening.await;
        model.update(cx, |m, cx| {
            m.popup.opening = false;
            cx.notify();
        });
    })
    .detach();
}

pub struct Popup {
    model: Entity<Model>,
    say: Say,
    shape: Shape,
    place: Place,
    leaving: bool,
    staying: Option<Task<()>>,
}

impl Popup {
    fn new(model: Entity<Model>, say: Say, shape: Shape, place: Place, cx: &mut Context<Self>) -> Self {
        cx.observe(&model, |_, _, cx| cx.notify()).detach();
        Self { model, say, shape, place, leaving: false, staying: None }
    }

    fn stay(&mut self, long: Duration, window: &Window, cx: &mut Context<Self>) {
        self.leaving = false;
        cx.notify();
        self.staying = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(long).await;
            while this.update_in(cx, |_, window, _| window.is_window_hovered()).unwrap_or(false) {
                cx.background_executor().timer(LOOK_AGAIN).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.leaving = true;
                cx.notify();
            });
            cx.background_executor().timer(LEAVE).await;
            let _ = this.update_in(cx, |_, window, _| window.remove_window());
        }));
    }

    fn act(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Model)) {
        self.model.update(cx, |m, cx| {
            f(m);
            cx.notify();
        });
    }

    fn song(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let slim = self.shape == SLIM;
        let item = self.model.read(cx).front().filter(|i| !i.name().is_empty()).cloned();
        let cover = self.model.update(cx, |m, _| m.cover(item.as_ref().and_then(|i| i.cover("default"))));
        let (title, under) = match (&item, self.say) {
            (Some(i), Say::Liked(true)) => ("Added to Liked Songs".to_owned(), i.name().to_owned()),
            (Some(i), Say::Liked(false)) => ("Removed from Liked Songs".to_owned(), i.name().to_owned()),
            (Some(i), _) => (i.name().to_owned(), i.artists()),
            (None, _) => ("Rusty Player".to_owned(), "New songs show up here".to_owned()),
        };
        let (side, round, pad) = if slim { (38., 19., 8.) } else { (60., 14., 12.) };
        let names = div()
            .id("popup-names")
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(if slim { 0. } else { 3. }))
            .line_height(relative(1.25))
            .child(label(title, if slim { 14. } else { 15. }, FontWeight::BOLD, theme::text()).truncate())
            .child(label(under, if slim { 12. } else { 13. }, FontWeight::NORMAL, theme::text_2()).truncate());
        let front = div()
            .id("popup-song")
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(12.))
            .cursor_pointer()
            .child(art(cover, px(side), px(round)))
            .child(names)
            .on_click(|_, _, cx| cx.defer(show_app));
        let end = match (self.say, item) {
            (Say::Liked(on), _) => div().pr(px(8.)).child(icon(if on { "heart-fill" } else { "heart" }, 18., theme::accent())).into_any_element(),
            (_, Some(item)) if !slim => {
                let saved = self.model.read(cx).is_saved(&item.uri);
                let like = PlayerBar::button("popup-like", if saved { "heart-fill" } else { "heart" }, 18., if saved { theme::accent() } else { theme::text_2() })
                    .on_click(cx.listener(move |this, _, _, cx| this.act(cx, |m| m.toggle_saved(item.uri.clone()))));
                let next = PlayerBar::button("popup-next", "next", 18., theme::text_2()).on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::skip_next)));
                div().debug_selector(|| "popup-buttons".into()).flex().flex_none().gap(px(2.)).child(like).child(next).into_any_element()
            }
            _ => div().into_any_element(),
        };
        div().size_full().flex().items_center().gap(px(8.)).pl(px(pad)).pr(px(if slim { 16. } else { 12. })).child(front).child(end).into_any_element()
    }

    fn level(&self, cx: &Context<Self>) -> AnyElement {
        let volume = self.model.read(cx).playback.volume.min(100);
        let picture = match volume {
            0 => "volume-off",
            1..50 => "volume-low",
            _ => "volume",
        };
        let line = div()
            .flex_1()
            .h(px(5.))
            .rounded(px(2.5))
            .bg(theme::track())
            .child(div().h_full().w(relative(f32::from(volume) / 100.)).rounded(px(2.5)).bg(theme::accent()));
        let words = if volume == 0 { "Muted".to_owned() } else { format!("{volume}%") };
        let amount = label(words, 13., FontWeight::SEMIBOLD, theme::text()).w(px(44.)).flex_none().text_right();
        div().size_full().px(px(18.)).flex().items_center().gap(px(12.)).child(icon(picture, 18., theme::text())).child(line).child(amount).into_any_element()
    }
}

impl Render for Popup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let inside = if self.say == Say::Volume { self.level(cx) } else { self.song(cx) };
        let leaving = self.leaving;
        let from = if is_low(self.place) { SLIDE } else { -SLIDE };
        let card = theme::floating(div(), self.shape.round)
            .debug_selector(|| "popup".into())
            .relative()
            .w(px(self.shape.wide))
            .h(px(self.shape.high))
            .overflow_hidden()
            .text_color(theme::text())
            .font_family(theme::font())
            .child(inside);
        let moves = gpui::Animation::new(if leaving { LEAVE } else { ARRIVE }).with_easing(gpui::ease_out_quint());
        div().size_full().flex().items_center().justify_center().child(card.with_animation(("popup", usize::from(leaving)), moves, move |el, t| {
            let away = if leaving { t } else { 1. - t };
            el.opacity(1. - away).top(px(away * from))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_shows_up_where_it_was_asked_to() {
        let area = Bounds { origin: point(gpui::px(0.), gpui::px(0.)), size: size(gpui::px(1920.), gpui::px(1040.)) };
        let card = size(gpui::px(300.), gpui::px(80.));
        let at = |place| {
            let b = spot(place, card, area, gpui::px(10.));
            assert!(area.contains(&b.origin) && area.contains(&b.bottom_right()), "{place:?} {b:?}");
            (f32::from(b.origin.x), f32::from(b.origin.y))
        };
        assert_eq!(at(Place::BottomRight), (1610., 950.));
        assert_eq!(at(Place::TopMiddle), (810., 10.));
        assert_eq!(at(Place::BottomLeft), (10., 950.));
        assert!(Place::ALL.iter().all(|&p| at(p).0 >= 10.));
    }
}
