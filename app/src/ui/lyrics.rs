use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, Context, FontWeight, IntoElement, ParentElement, Rgba, ScrollHandle, SpringAnimation, SpringConfig,
    Styled, Task, Window, div, point, prelude::*, relative,
};

use super::shell::Shell;
use super::zoom::{px, unpx};
use super::room;
use super::{Model, art, icon, label, motion, theme};
use crate::lyrics::{Found, active, next_at};

const SIZES: [f32; 7] = [24., 28., 32., 36., 42., 48., 56.];
const USUAL: usize = 3;
const FULL_BY: f32 = 1.35;
const EYE: f32 = 0.36;
const SETTLE: f32 = 0.16;
const LEFT_ALONE: Duration = Duration::from_secs(5);
const RISE: Duration = Duration::from_millis(500);
const LIGHT: SpringConfig = SpringConfig::new(182., 27., 1.);
const NEXT: f32 = 0.82;
const FADE_TOP: f32 = 56.;
const FADE_BOTTOM: f32 = 96.;
const TOOL: f32 = 40.;
const COLUMN_GAP: f32 = 72.;
const BESIDE: f32 = 820.;

#[derive(Default)]
pub(super) struct Reader {
    pub(super) full: bool,
    scroll: ScrollHandle,
    song: String,
    at: Option<usize>,
    tick: Option<Task<()>>,
    stepped: Option<Instant>,
    left_alone: Option<Instant>,
}

fn light(from_now: Option<isize>) -> f32 {
    match from_now {
        Some(0) => 1.,
        Some(1) => NEXT,
        Some(2) => 0.6,
        Some(n) if n < 0 => 0.35,
        _ => 0.45,
    }
}

fn shade(light: f32) -> Rgba {
    let moon = ((light - NEXT) / (1. - NEXT)).clamp(0., 1.);
    theme::mix(theme::text().opacity(light.clamp(0., NEXT)), theme::accent(), moon)
}

fn edge(top: f32, bottom: f32, room: f32) -> f32 {
    (bottom / FADE_TOP).min((room - top) / FADE_BOTTOM).clamp(0., 1.)
}

fn size_index(saved: u8) -> usize {
    SIZES.iter().position(|s| *s == f32::from(saved)).unwrap_or(USUAL)
}

fn message(text: &str) -> AnyElement {
    div().size_full().flex().items_center().justify_center().child(label(text.to_owned(), 22., FontWeight::BOLD, theme::text_2())).into_any_element()
}

fn tool(id: &'static str, face: impl IntoElement) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .size(px(TOOL))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme::key())
        .shadow(vec![theme::rim(0.2)])
        .cursor_pointer()
        .child(motion::halo(id, theme::haze(), TOOL / 2.))
        .child(face)
}

impl Shell {
    fn follow(&mut self, window: &mut Window, cx: &Context<Self>) {
        let reader = &mut self.lyrics;
        if reader.left_alone.is_some_and(|until| Instant::now() < until) {
            reader.stepped = None;
            return;
        }
        let Some(ix) = reader.at else { return };
        let Some(line) = reader.scroll.bounds_for_item(ix) else {
            window.request_animation_frame();
            return;
        };
        let (view, deepest) = (reader.scroll.bounds(), f32::from(reader.scroll.max_offset().y));
        let goal = f32::from(line.center().y - view.top()) - f32::from(view.size.height) * EYE;
        let goal = goal.clamp(0., deepest.max(0.));
        let now = -f32::from(reader.scroll.offset().y);
        let left = goal - now;
        if left.abs() < 0.5 || cx.reduce_motion() {
            if left != 0. {
                reader.scroll.set_offset(point(gpui::px(0.), gpui::px(-goal)));
            }
            reader.stepped = None;
            return;
        }
        let passed = reader.stepped.replace(Instant::now()).map_or(1. / 60., |t| t.elapsed().as_secs_f32().min(0.05));
        reader.scroll.set_offset(point(gpui::px(0.), gpui::px(-(now + left * (1. - (-passed / SETTLE).exp())))));
        window.request_animation_frame();
    }

    pub(super) fn read_full_screen(&mut self, full: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.lyrics.full != full {
            self.lyrics.full = full;
            if window.is_fullscreen() != full {
                window.toggle_fullscreen();
            }
            cx.notify();
        }
    }

    fn resize_lyrics(&mut self, by: isize, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            let to = size_index(m.prefs.lyrics_size).saturating_add_signed(by).min(SIZES.len() - 1);
            m.prefs.lyrics_size = SIZES[to] as u8;
            m.prefs.save();
            cx.notify();
        });
    }

    fn lyrics_tools(&mut self, timed: Option<bool>, full: bool, cx: &mut Context<Self>) -> AnyElement {
        let size = |id: &'static str, letter: f32, by: isize| {
            tool(id, label("A", letter, FontWeight::BOLD, theme::text())).on_click(cx.listener(move |this, _, _, cx| this.resize_lyrics(by, cx)))
        };
        let (smaller, larger) = (size("read-smaller", 12., -1), size("read-larger", 17., 1));
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .children(timed.map(|timed| {
                let text = if timed { "Synced" } else { "Not synced" };
                div().h(px(30.)).px(px(12.)).flex().items_center().rounded_full().bg(theme::haze()).child(label(text, 12., FontWeight::SEMIBOLD, theme::soft()))
            }))
            .child(smaller)
            .child(larger)
            .when(!crate::mobile(), |d| d.child(
                tool("read-full", icon(if full { "full-exit" } else { "full" }, 16., theme::text()))
                    .on_click(cx.listener(move |this, _, window, cx| this.read_full_screen(!full, window, cx))),
            ))
            .when(!full, |d| {
                d.child(tool("read-close", icon("chevron-down", 18., theme::text())).on_click(cx.listener(|this, _, _, cx| {
                    this.model.update(cx, |m, cx| {
                        m.toggle_lyrics();
                        cx.notify();
                    })
                })))
            })
            .into_any_element()
    }

    fn lyrics_song(&mut self, size: f32, tint: Rgba, full: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (item, cover, playing) = self.model.update(cx, |m, _| {
            let item = m.front()?.clone();
            let cover = m.cover(item.cover("large"));
            Some((item, cover, m.heard().0))
        })?;
        let act = |id: &'static str, name: &'static str, size: f32, run: fn(&mut Model)| {
            tool(id, icon(name, size, theme::text())).on_click(cx.listener(move |this, _, _, cx| {
                this.model.update(cx, |m, cx| {
                    run(m);
                    cx.notify();
                })
            }))
        };
        let controls = full.then(|| {
            div()
                .pt(px(22.))
                .flex()
                .gap(px(10.))
                .child(act("read-prev", "prev", 18., |m| m.skip_prev()))
                .child(act("read-play", if playing { "pause" } else { "play" }, 18., Model::toggle_play).shadow(vec![theme::glow(theme::accent(), 0.25, 24.)]))
                .child(act("read-next", "next", 18., Model::skip_next))
        });
        let cover = div()
            .rounded(px(36.))
            .shadow(vec![theme::glow(tint, 0.42, 80.), theme::drop_shadow(0.3, 30., 70.)])
            .child(art(cover, px(size), px(36.)));
        Some(
            div()
                .debug_selector(|| "lyrics-song".into())
                .w(px(size))
                .flex_none()
                .pt(px(TOOL + 16.))
                .flex()
                .flex_col()
                .child(cover)
                .child(label(item.name().to_owned(), 34., FontWeight::BOLD, theme::text()).pt(px(24.)).line_height(relative(1.15)))
                .child(label(item.artists(), 18., FontWeight::NORMAL, theme::soft()).pt(px(4.)))
                .children(controls)
                .into_any_element(),
        )
    }

    pub(super) fn lyrics_page(&mut self, full: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (found, song, tint, playing, at, saved) = self.model.update(cx, |m, cx| {
            let found = m.want_lyrics();
            let (song, cover) = m.front().map(|i| (i.uri.clone(), i.cover("large").map(str::to_owned))).unwrap_or_default();
            let tint = m.tint(cover.as_deref(), cx).unwrap_or(theme::selected());
            let (playing, at) = m.heard();
            (found, song, tint, playing, at.max(0.) as u64, m.prefs.lyrics_size)
        });
        if self.lyrics.song != song {
            self.lyrics.song = song;
            self.lyrics.at = None;
            self.lyrics.left_alone = None;
            self.lyrics.scroll.set_offset(point(gpui::px(0.), gpui::px(0.)));
        }
        let lines = match &found {
            Some(Found::Lines(lines)) => Some(lines.clone()),
            _ => None,
        };
        let timed = lines.as_ref().map(|l| l.iter().any(|l| l.at.is_some()));
        let (wide, tall) = (window.viewport_size().width, unpx(window.viewport_size().height));
        let (wide, floor) = if full { (unpx(wide), 40.) } else { (self.main_w, room::floor()) };
        let size = (tall - room::top() - TOOL - floor - 150.).min(wide * 0.36).min(if full { 560. } else { 400. });
        let song = (wide >= BESIDE && size > 120.).then(|| self.lyrics_song(size, tint, full, cx)).flatten();
        let tools = self.lyrics_tools(timed, full, cx);
        let page = move |lines: AnyElement| {
            div()
                .size_full()
                .relative()
                .flex()
                .gap(px(COLUMN_GAP))
                .px(px(if full { 92. } else { room::page_x() }))
                .pt(px(room::top()))
                .pb(px(floor))
                .children(song)
                .child(div().flex_1().min_w_0().h_full().flex().flex_col().gap(px(16.)).child(tools).child(lines))
                .into_any_element()
        };
        let Some(lines) = lines else {
            let text = match found {
                Some(Found::Looking) => "Looking for the lyrics",
                Some(Found::Failed) => "Could not load the lyrics. Open them again to retry.",
                None => "Play a song to see its lyrics",
                _ => "No lyrics found for this song",
            };
            return page(div().relative().flex_1().min_h_0().child(message(text)).into_any_element());
        };
        let now = active(&lines, at);
        self.lyrics.at = now;
        self.lyrics.tick = next_at(&lines, at).filter(|_| playing).map(|next| {
            let wait = Duration::from_millis(next - at + 10);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
        });
        self.follow(window, cx);

        let letter = SIZES[size_index(saved)] * if full { FULL_BY } else { 1. };
        let (view, moved) = (self.lyrics.scroll.bounds(), self.lyrics.scroll.offset().y);
        let rows: Vec<_> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let from_now = now.map(|n| i as isize - n as isize);
                let is_now = from_now == Some(0);
                let target = if line.at.is_some() { light(from_now) } else { 0.85 };
                let seen = self.lyrics.scroll.bounds_for_item(i).map_or(1., |b| {
                    let top = f32::from(b.top() + moved - view.top());
                    edge(top, top + f32::from(b.size.height), f32::from(view.size.height))
                });
                let (text, start) = (if line.text.is_empty() { "♪".to_owned() } else { line.text.clone() }, line.at);
                div()
                    .id(("lyric", i))
                    .group("lyric")
                    .relative()
                    .flex_none()
                    .max_w_full()
                    .opacity(seen)
                    .text_size(px(letter))
                    .line_height(relative(1.25))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .when_some(start, |d, start| {
                        d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                            this.lyrics.left_alone = None;
                            this.model.update(cx, |m, cx| {
                                let long = m.front_long();
                                if long > 0. {
                                    m.seek_to((start as f64 / long) as f32);
                                }
                                cx.notify();
                            });
                        }))
                    })
                    .with_spring(("lyric-light", i), SpringAnimation::new(LIGHT).to(gpui::px(target * 100.)), move |el, v| {
                        let lit = f32::from(v) / 100.;
                        let moon = ((lit - NEXT) / (1. - NEXT)).clamp(0., 1.);
                        let words = div().relative().child(text);
                        let words = if is_now {
                            words.with_animation(("lyric-rise", i), Animation::new(RISE).with_easing(|t| 1. - (1. - t).powi(3)), |el, t| el.top(px((1. - t) * 6.))).into_any_element()
                        } else {
                            words.into_any_element()
                        };
                        let halo = div().absolute().left(px(letter)).right(px(letter)).top(relative(0.35)).bottom(relative(0.35)).rounded_full();
                        el.text_color(shade(lit))
                            .when(start.is_some() && !is_now, |d| d.hover(|s| s.text_color(theme::text())))
                            .when(moon > 0., |d| d.child(halo.shadow(vec![theme::glow(theme::accent(), 0.13 * moon, letter * 1.1)])))
                            .child(words)
                    })
            })
            .collect();
        page(
            div()
                .id("lyrics")
                .debug_selector(|| "lyrics".into())
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.lyrics.scroll)
                .children(super::touch::rides("lyrics"))
                .on_scroll(cx.listener(|this, _, _, _| this.lyrics.left_alone = Some(Instant::now() + LEFT_ALONE)))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(letter * 0.6))
                .pr(px(24.))
                .pb(view.size.height * 0.6)
                .children(rows)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_being_sung_is_the_brightest() {
        let lights: Vec<f32> = (-2..=4).map(|n| light(Some(n))).collect();
        assert_eq!(lights, [0.35, 0.35, 1., 0.82, 0.6, 0.45, 0.45]);
        assert_eq!(shade(1.), theme::accent());
        assert_eq!(shade(0.35), theme::text().opacity(0.35));
    }

    #[test]
    fn lines_fade_at_both_edges() {
        assert_eq!(edge(200., 240., 600.), 1.);
        assert_eq!(edge(-60., -10., 600.), 0.);
        assert!(edge(-10., 28., 600.) < 1.);
        assert!(edge(560., 600., 600.) < 0.5);
    }

    #[test]
    fn an_unknown_saved_size_is_the_usual_one() {
        assert_eq!(size_index(0), USUAL);
        assert_eq!(SIZES[size_index(48)], 48.);
    }
}
