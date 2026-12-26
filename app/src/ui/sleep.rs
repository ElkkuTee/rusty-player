use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, Task, deferred, div, prelude::*};

use super::player_bar::PlayerBar;
use super::zoom::px;
use super::{Model, icon, label, now_ms, theme};

const MINUTES: [u64; 5] = [15, 30, 45, 60, 90];
const FADE: Duration = Duration::from_secs(20);
const TICK: Duration = Duration::from_millis(500);
const QUIET: Duration = Duration::from_millis(1500);
const SONG_OVER_MS: f64 = 700.;
const NEAR_END_MS: f64 = 3000.;
const ROW_H: f32 = 38.;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Until {
    Time(Instant),
    SongEnd,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Fade {
    from: u8,
    now: u8,
}

pub struct Sleep {
    until: Until,
    fade: Option<Fade>,
    own_volume: bool,
    song: Option<String>,
    near_end: bool,
    _ticking: Task<()>,
}

fn faded(from: u8, left: Duration) -> u8 {
    (f32::from(from) * (left.as_secs_f32() / FADE.as_secs_f32()).clamp(0., 1.)).round() as u8
}

fn left_text(left: Duration) -> String {
    let secs = left.as_secs_f32().ceil() as u64;
    if secs <= 60 { "1 min".to_owned() } else { format!("{} min", secs.div_ceil(60)) }
}

impl Model {
    fn sleep(&mut self, until: Until, cx: &mut Context<Self>) {
        self.stay_awake();
        let ticking = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let now = cx.background_executor().now();
                let on = this.update(cx, |m, cx| {
                    m.sleep_tick(now, cx);
                    cx.notify();
                    m.sleep.is_some()
                });
                if !on.unwrap_or(false) {
                    break;
                }
            }
        });
        let song = self.playback.uri().map(str::to_owned);
        self.sleep = Some(Sleep { until, fade: None, own_volume: true, song, near_end: false, _ticking: ticking });
        cx.notify();
    }

    pub(super) fn sleep_in(&mut self, long: Duration, cx: &mut Context<Self>) {
        let end = cx.background_executor().now() + long;
        self.sleep(Until::Time(end), cx);
    }

    pub(super) fn sleep_after_song(&mut self, cx: &mut Context<Self>) {
        self.sleep(Until::SongEnd, cx);
    }

    pub(super) fn stay_awake(&mut self) {
        if let Some(Fade { from, now }) = self.sleep.take().and_then(|s| s.fade)
            && self.playback.volume == now
        {
            self.set_volume(from, true);
        }
    }

    pub(super) fn sleep_left(&self, now: Instant) -> Option<String> {
        self.sleep.as_ref().map(|s| match s.until {
            Until::Time(end) => left_text(end.saturating_duration_since(now)),
            Until::SongEnd => "This song".to_owned(),
        })
    }

    fn sleep_tick(&mut self, now: Instant, cx: &mut Context<Self>) {
        let (playing, uri) = (self.playback.playing(), self.playback.uri().map(str::to_owned));
        let left_ms = self.front_long() - self.heard().1;
        let (here, long) = (self.remote.is_none(), self.front_long());
        let volume = self.playback.volume;
        let Some(sleep) = self.sleep.as_mut() else { return };
        match sleep.until {
            Until::Time(end) => {
                let left = end.saturating_duration_since(now);
                if left.is_zero() {
                    return self.fall_asleep(cx);
                }
                if left > FADE || !playing || !here || !sleep.own_volume {
                    return;
                }
                if sleep.fade.is_some_and(|f| f.now != volume) {
                    (sleep.own_volume, sleep.fade) = (false, None);
                    return;
                }
                let from = sleep.fade.map_or(volume, |f| f.from);
                let to = faded(from, left);
                sleep.fade = Some(Fade { from, now: to });
                if to != volume {
                    self.set_volume(to, true);
                }
            }
            Until::SongEnd => {
                if sleep.song != uri {
                    if sleep.near_end {
                        return self.fall_asleep(cx);
                    }
                    (sleep.song, sleep.near_end) = (uri, false);
                } else if playing && long > 0. {
                    sleep.near_end = left_ms < NEAR_END_MS;
                    if left_ms < SONG_OVER_MS {
                        self.fall_asleep(cx);
                    }
                }
            }
        }
    }

    fn fall_asleep(&mut self, cx: &mut Context<Self>) {
        let fade = self.sleep.take().and_then(|s| s.fade);
        if self.playback.playing() {
            let pause = self.playback.set_playing(false, now_ms());
            self.send(pause);
        }
        self.show_notice("Sleep timer: the music is paused. Good night".into(), cx);
        if let Some(Fade { from, now }) = fade {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(QUIET).await;
                let _ = this.update(cx, |m, cx| {
                    if m.playback.volume == now {
                        m.set_volume(from, true);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
}

impl PlayerBar {
    fn sleep_row(&self, id: usize, name: String, cx: &mut Context<Self>, act: impl Fn(&mut Model, &mut Context<Model>) + 'static) -> AnyElement {
        div()
            .id(("sleep-row", id))
            .h(px(ROW_H))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(theme::key()))
            .child(label(name, 14., FontWeight::MEDIUM, theme::text()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sleep_open = false;
                this.model.update(cx, |m, cx| {
                    act(m, cx);
                    cx.notify();
                });
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn sleep_button(&mut self, roomy: bool, cx: &mut Context<Self>) -> gpui::Div {
        let left = self.model.read(cx).sleep_left(cx.background_executor().now());
        let on = left.is_some();
        let ink = if on || self.sleep_open { theme::accent() } else { theme::text_2() };
        let tip = left.as_ref().map_or("Sleep timer".to_owned(), |l| if l == "This song" { "Stops after this song".to_owned() } else { format!("Stops in {l}") });
        let button = div()
            .id("sleep")
            .relative()
            .h(px(32.))
            .min_w(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded_full()
            .cursor_pointer()
            .when(on && roomy, |d| d.px(px(10.)))
            .hover(|s| s.bg(theme::haze()))
            .child(icon("moon", 18., ink))
            .children(left.filter(|_| roomy).map(|l| label(l, 12., FontWeight::SEMIBOLD, theme::accent()).flex_none()))
            .when(!self.sleep_open, |d| d.tooltip(super::tip(tip)))
            .on_click(cx.listener(|this, e, _, cx| {
                if !this.model.update(cx, |m, _| m.just_dismissed(e)) {
                    this.sleep_open = !this.sleep_open;
                    cx.notify();
                }
            }));
        let card = self.sleep_open.then(|| {
            let mut rows: Vec<AnyElement> = MINUTES.iter().enumerate().map(|(i, &m)| self.sleep_row(i, format!("{m} minutes"), cx, move |model, cx| model.sleep_in(Duration::from_secs(m * 60), cx))).collect();
            rows.push(self.sleep_row(10, "End of this song".into(), cx, |m, cx| m.sleep_after_song(cx)));
            if on {
                rows.push(self.sleep_row(11, "Turn off".into(), cx, |m, _| m.stay_awake()));
            }
            let card = theme::floating(div(), 20.)
                .debug_selector(|| "sleep-card".into())
                .occlude()
                .w(px(196.))
                .p(px(8.))
                .flex()
                .flex_col()
                .child(label("Stop the music after", 13., FontWeight::BOLD, theme::text_2()).px(px(12.)).pt(px(6.)).pb(px(6.)))
                .children(rows)
                .on_mouse_down_out(cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    this.sleep_open = false;
                    this.model.update(cx, |m, _| m.dismiss_at(e.position));
                    cx.notify();
                }));
            deferred(div().absolute().bottom(px(52.)).right(px(-70.)).child(super::menu::reveal(card, "sleep-in", 8.))).with_priority(1)
        });
        div().relative().flex_none().child(button).children(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_volume_goes_down_gently() {
        let steps: Vec<u8> = (0..=20).rev().step_by(5).map(|s| faded(60, Duration::from_secs(s))).collect();
        assert_eq!(steps, [60, 45, 30, 15, 0]);
        assert_eq!(faded(60, Duration::from_secs(90)), 60);
    }

    #[test]
    fn time_left_reads_in_minutes() {
        assert_eq!(left_text(Duration::from_secs(1800)), "30 min");
        assert_eq!(left_text(Duration::from_secs(1741)), "30 min");
        assert_eq!(left_text(Duration::from_secs(12)), "1 min");
    }
}
