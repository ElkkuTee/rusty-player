//! The Drift page: a radio dial with a genre at every stop.
use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnimationExt, AnyElement, Bounds, Context, FontWeight, IntoElement, MouseButton, ParentElement, Pixels, Styled, div, point, prelude::*, size};

use super::pages::{main_pill, soft_pill};
use super::player_bar::{follow_mouse, measure};
use super::shell::Shell;
use super::zoom::{px, unpx};
use super::{art, label, theme};
use engine::drift::genres;

/// Between two genres on the dial.
const STOP_W: f32 = 130.;
const TICKS: i64 = 10;
const DIAL_H: f32 = 132.;
const LINE: f32 = 86.;
const SONG_W: f32 = 228.;
const SONGS: usize = 5;
/// A press that moved less than this is a click on a genre.
const STILL: f32 = 5.;

#[derive(Default)]
pub(super) struct Tuner {
    /// The genre in the middle. The number goes on past the end of the list, so the dial always turns the short way.
    at: i64,
    ready: bool,
    grab: Option<(f32, f32)>,
    room: Rc<Cell<Bounds<Pixels>>>,
}

fn genre_at(stop: i64) -> usize {
    stop.rem_euclid(genres().len() as i64) as usize
}

impl Tuner {
    fn turn_to(&mut self, genre: usize) {
        let all = genres().len() as i64;
        let ahead = (genre as i64 - self.at).rem_euclid(all);
        self.at += if ahead > all / 2 { ahead - all } else { ahead };
    }
}

/// The lines and names around the place `at`, which is measured in genres.
fn scale(at: f32, wide: f32, pick: impl Fn(i64) -> AnyElement) -> gpui::Div {
    let half = wide / 2.;
    let reach = (half / STOP_W).ceil() as i64 + 1;
    let middle = at.round() as i64;
    let (ink, faint, base) = (theme::soft(), theme::text_2().opacity(0.4), at);
    let lines = gpui::canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let line = |x: f32, wide: f32, high: f32| Bounds::new(point(b.origin.x + px(x - wide / 2.), b.origin.y + px(LINE - high)), size(px(wide), px(high)));
            for stop in (middle - reach)..=(middle + reach) {
                for tick in 0..TICKS {
                    let x = half + (stop as f32 + tick as f32 / TICKS as f32 - base) * STOP_W;
                    let seen = (1.15 - (x - half).abs() / half).clamp(0., 1.);
                    let (w, h, colour) = if tick == 0 { (2., 40., ink) } else { (1.5, 16., faint) };
                    window.paint_quad(gpui::fill(line(x, w, h), colour.opacity(colour.a * seen)));
                }
            }
        },
    )
    .absolute()
    .inset_0();
    let names = ((middle - reach)..=(middle + reach)).map(|stop| {
        let x = half + (stop as f32 - at) * STOP_W;
        let seen = (1.15 - (x - half).abs() / half).clamp(0., 1.);
        div().absolute().left(px(x - STOP_W / 2.)).top_0().w(px(STOP_W)).h_full().opacity(seen).child(pick(stop))
    });
    let needle = div().absolute().left(px(half - 2.)).top_0().w(px(4.)).h(px(LINE + 6.)).rounded(px(2.)).bg(theme::accent());
    div().relative().w(px(wide)).h(px(DIAL_H)).overflow_hidden().child(lines).children(names).child(needle)
}

/// The dial as a small sign, for the cards that lead to Drift.
pub(super) fn sign(wide: f32, high: f32) -> AnyElement {
    let (ink, gold) = (theme::soft().opacity(0.6), theme::accent());
    gpui::canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let (dot, low) = (high * 0.095, b.origin.y + px(high));
            let bar = |x: f32, w: f32, h: f32| Bounds::new(point(b.origin.x + px(x - w / 2.), low - px(h)), size(px(w), px(h)));
            for i in 0..11 {
                let x = wide * (0.5 + i as f32) / 11.;
                if i != 5 {
                    let tall = if matches!(i, 2 | 8) { 0.42 } else { 0.2 };
                    window.paint_quad(gpui::fill(bar(x, 2., high * tall), ink).corner_radii(px(1.)));
                }
            }
            window.paint_quad(gpui::fill(bar(wide / 2., 3.5, high - dot), gold).corner_radii(px(1.5)));
            let ball = Bounds::new(point(b.origin.x + px(wide / 2. - dot), b.origin.y), size(px(dot * 2.), px(dot * 2.)));
            window.paint_quad(gpui::fill(ball, gold).corner_radii(px(dot)));
        },
    )
    .w(px(wide))
    .h(px(high))
    .flex_none()
    .into_any_element()
}

/// What the page has room for. In a window that is always everything.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Fits {
    dial: f32,
    songs: usize,
    slider: bool,
}

impl Fits {
    fn now() -> Self {
        let room = super::room::now();
        if !room.phone {
            return Self { dial: DIAL_H, songs: SONGS, slider: true };
        }
        Self::on_phone(room.tall - super::hand::now().frame.above - room.top - room.floor - 40.)
    }

    fn on_phone(tall: f32) -> Self {
        // The name of the genre, the slider and the two buttons, with some air between them.
        const WORDS: f32 = 66.;
        const LOW: f32 = 110.;
        const AIR: f32 = 36.;
        const SONG: f32 = 64.;
        let free = tall - WORDS - LOW - AIR - DIAL_H;
        if free >= 0. {
            return Self { dial: DIAL_H, songs: (free / SONG).min(4.) as usize, slider: true };
        }
        let dial = 96.;
        Self { dial, songs: 0, slider: tall - WORDS - LOW - AIR - dial >= 0. }
    }
}

impl Shell {
    /// Turns the dial. While Drift plays, the music follows it.
    fn tune(&mut self, stop: i64, cx: &mut Context<Self>) {
        self.tuner.at = stop;
        let genre = genre_at(stop);
        self.model.update(cx, |m, cx| {
            if m.dial().is_some_and(|d| d.genre != genre) {
                m.drift_to(genre);
            }
            cx.notify();
        });
        cx.notify();
    }

    fn turn(&mut self, x: f32, released: bool, cx: &mut Context<Self>) {
        let Some((from, _)) = self.tuner.grab else { return };
        let moved = x - from;
        if !released {
            self.tuner.grab = Some((from, moved));
            return cx.notify();
        }
        self.tuner.grab = None;
        let stops = if moved.abs() < STILL { (from - unpx(self.tuner.room.get().center().x)) / STOP_W } else { -moved / STOP_W };
        self.tune(self.tuner.at + stops.round() as i64, cx);
    }

    fn slide_new(&mut self, to: f32, settled: bool, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            m.set_drift_new((to * 100.).round() as u8, settled);
            cx.notify();
        });
        cx.notify();
    }

    pub(super) fn drift_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let phone = super::room::phone();
        let fits = Fits::now();
        let (dial, first, new) = {
            let m = self.model.read(cx);
            (m.dial(), (!self.tuner.ready).then(|| m.drift_start()), m.drift_new())
        };
        if let Some(first) = first {
            self.tuner.at = first as i64;
            self.tuner.ready = true;
        }
        if let Some(d) = &dial
            && self.tuner.grab.is_none()
        {
            self.tuner.turn_to(d.genre);
        }
        let on = dial.is_some();
        let drag = self.tuner.grab.map_or(0., |(_, moved)| moved);
        let shown = genre_at((self.tuner.at as f32 - drag / STOP_W).round() as i64);
        let words = match &dial {
            Some(d) if d.tuning => "Finding songs".to_owned(),
            Some(d) if d.stay => "You stay here".to_owned(),
            Some(d) => d.next.map_or_else(|| "Finding the next stop".to_owned(), |next| format!("Next stop: {}", genres()[next].name)),
            None => "A new genre every few songs".to_owned(),
        };
        let head = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .child(label(genres()[shown].name, if phone { 34. } else { 52. }, FontWeight::BOLD, theme::text()).debug_selector(|| "drift-genre".into()).line_height(gpui::relative(1.15)))
            .child(label(words, if phone { 15. } else { 18. }, FontWeight::NORMAL, theme::soft()));
        let wide = self.main_w;
        let at = self.tuner.at as f32 * STOP_W - drag;
        let now = self.tuner.at;
        let strip = div().absolute().inset_0().with_spring("dial-turn", gpui::SpringAnimation::new(super::library::PANEL_SPRING).to(px(at)), move |el, at| {
            el.child(scale(unpx(at) / STOP_W, wide, |stop| {
                let ink = if stop == now { theme::accent() } else { theme::soft() };
                div().absolute().left_0().right_0().bottom(px(6.)).flex().justify_center().child(label(genres()[genre_at(stop)].name, 15., FontWeight::SEMIBOLD, ink)).into_any_element()
            }))
        });
        let dial_view = div()
            .id("dial")
            .debug_selector(|| "dial".into())
            .relative()
            .w(px(wide))
            .h(px(fits.dial))
            .flex_none()
            .cursor_pointer()
            .child(measure(&self.tuner.room))
            .child(follow_mouse(cx, |this: &mut Self, to, released, cx| this.turn(unpx(to.x), released, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    this.tuner.grab = Some((unpx(e.position.x), 0.));
                    cx.notify();
                }),
            )
            .child(strip);
        let songs = self.drift_next(fits.songs, cx);
        let slider = div()
            .w(px(if phone { wide - 2. * super::room::page_x() } else { 260. }))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(label("Songs I know", 13., FontWeight::NORMAL, theme::soft()))
                    .child(label("New to me", 13., FontWeight::NORMAL, theme::soft())),
            )
            .child(self.slider("drift-new", None, f32::from(new) / 100., Self::slide_new, cx));
        let stay = dial.as_ref().map(|d| {
            soft_pill("drift-stay", if d.stay { "Move on" } else { "Stay here" }).debug_selector(|| "drift-stay".into()).on_click(cx.listener(|this, _, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.toggle_stay();
                    cx.notify();
                })
            }))
        });
        let go = if on {
            main_pill("drift-go", "drift", "Switch it up").on_click(cx.listener(|this, _, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.switch_it_up();
                    cx.notify();
                })
            }))
        } else {
            main_pill("drift-go", "play", "Start drifting").on_click(cx.listener(|this, _, _, cx| {
                let genre = genre_at(this.tuner.at);
                this.model.update(cx, |m, cx| {
                    m.drift(Some(genre));
                    m.tell_if_waiting(cx);
                    cx.notify();
                })
            }))
        };
        let stay = stay.map(|el| if phone { el.flex_1().min_w_0().px(px(8.)).justify_center() } else { el });
        // The one that people press most is wider under a thumb.
        let go = div().when(phone && on, |d| d.flex_grow(1.5).flex_basis(px(0.)).min_w_0().flex().justify_center()).child(go.debug_selector(|| "drift-go".into()));
        let buttons = div().flex().items_center().justify_center().gap(px(12.)).children(stay).child(go);
        let low = div()
            .px(px(super::room::page_x()))
            .flex()
            .gap(px(16.))
            .map(|d| if phone { d.flex_col() } else { d.items_end().justify_between() })
            .children(fits.slider.then_some(slider))
            .child(buttons);
        div()
            .debug_selector(|| "drift".into())
            .flex_1()
            .min_h_0()
            .w_full()
            .pt(px(super::room::top() + 16.))
            .pb(px(super::room::floor() + 24.))
            .flex()
            .flex_col()
            .justify_between()
            .child(head)
            .child(dial_view)
            .children(songs)
            .child(low)
            .into_any_element()
    }

    /// The next songs of this stop, beside each other.
    fn drift_next(&mut self, most: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        if most == 0 {
            return None;
        }
        let room = self.main_w - 2. * super::room::page_x();
        let across = ((room / SONG_W) as usize).clamp(1, SONGS);
        let rows: Vec<_> = self.model.update(cx, |m, _| {
            if m.dial().is_none_or(|d| d.tuning) {
                return Vec::new();
            }
            m.next_up().iter().take(if super::room::phone() { most } else { across }).map(|q| (m.cover(q.item.cover("small")), q.item.name().to_owned(), q.item.artists())).collect()
        });
        let songs = rows.into_iter().enumerate().map(|(i, (cover, name, by))| {
            div()
                .id(("drift-song", i))
                .relative()
                .w(px((room / across as f32 - 12.).max(120.)))
                .p(px(4.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .child(super::motion::halo(("drift-song", i), theme::haze(), 8.))
                .child(art(cover, px(44.), false))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(label(name, 14., FontWeight::SEMIBOLD, theme::text()).truncate())
                        .child(label(by, 13., FontWeight::NORMAL, theme::text_2()).truncate()),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model.update(cx, |m, cx| {
                        m.skip_to(i);
                        cx.notify();
                    })
                }))
        });
        Some(div().min_h(px(52.)).px(px(super::room::page_x() - 4.)).flex().flex_wrap().gap(px(12.)).children(songs).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_page_drops_what_is_needed_least() {
        assert_eq!(Fits::on_phone(560.), Fits { dial: DIAL_H, songs: 3, slider: true });
        assert_eq!(Fits::on_phone(900.).songs, 4);
        assert_eq!(Fits::on_phone(360.), Fits { dial: DIAL_H, songs: 0, slider: true });
        assert_eq!(Fits::on_phone(320.), Fits { dial: 96., songs: 0, slider: true });
        assert_eq!(Fits::on_phone(260.), Fits { dial: 96., songs: 0, slider: false });
    }

    #[test]
    fn the_dial_turns_the_short_way_around() {
        let all = genres().len();
        let mut t = Tuner { at: 1, ..Default::default() };
        t.turn_to(all - 1);
        assert_eq!((t.at, genre_at(t.at)), (-1, all - 1));
        t.turn_to(2);
        assert_eq!((t.at, genre_at(t.at)), (2, 2));
        t.turn_to(2);
        assert_eq!(t.at, 2);
    }
}
