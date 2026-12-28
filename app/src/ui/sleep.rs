use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, Task, deferred, div, prelude::*};

use super::player_bar::PlayerBar;
use super::zoom::px;
use super::{Model, icon, label, now_ms, theme};
use super::touch::Hot as _;

const MINUTES: [u64; 5] = [15, 30, 45, 60, 90];
const FADE: Duration = Duration::from_secs(20);
const TICK: Duration = Duration::from_millis(500);
const QUIET: Duration = Duration::from_millis(1500);
const SONG_OVER_MS: f64 = 700.;
const NEAR_END_MS: f64 = 3000.;
const ROW_H: f32 = 38.;
const OWN_LEAST: u16 = 5;
const OWN_MOST: u16 = 12 * 60;
const OWN_FIRST: u16 = 120;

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

/// One step to a longer or shorter time. Long times change in bigger steps.
fn step(minutes: u16, longer: bool) -> u16 {
    let by = match if longer { minutes } else { minutes - 1 } {
        ..60 => 5,
        60..180 => 15,
        _ => 30,
    };
    if longer { minutes + by } else { minutes - by }.clamp(OWN_LEAST, OWN_MOST)
}

fn time_text(minutes: u16) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

impl Model {
    fn own_sleep(&self) -> u16 {
        match self.prefs.sleep_minutes {
            0 => OWN_FIRST,
            m => m.clamp(OWN_LEAST, OWN_MOST),
        }
    }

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
            .hot(theme::key())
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

    /// A time of your own: the buttons change it, and a click on it starts the timer.
    fn own_time_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let minutes = self.model.read(cx).own_sleep();
        let change = |id: &'static str, sign: &'static str, longer: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .size(px(30.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .bg(theme::key())
                .hot(theme::track())
                .child(icon(sign, 14., theme::text()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model.update(cx, |m, cx| {
                        m.prefs.sleep_minutes = step(m.own_sleep(), longer);
                        m.prefs.save();
                        cx.notify();
                    });
                    cx.notify();
                }))
        };
        let (less, more) = (change("sleep-less", "minus", false, cx), change("sleep-more", "plus", true, cx));
        let start = self.sleep_row(20, time_text(minutes), cx, move |m, cx| m.sleep_in(Duration::from_secs(u64::from(minutes) * 60), cx));
        div().flex().items_center().gap(px(4.)).pr(px(6.)).child(div().debug_selector(|| "sleep-own".into()).flex_1().min_w_0().child(start)).child(less).child(more).into_any_element()
    }

    pub(super) fn sleep_button(&mut self, roomy: bool, cx: &mut Context<Self>) -> gpui::Div {
        let left = self.model.read(cx).sleep_left(cx.background_executor().now());
        let on = left.is_some();
        let phone = super::room::phone();
        let ink = if on || self.sleep_open { theme::accent() } else if phone { theme::soft() } else { theme::text_2() };
        let tip = left.as_ref().map_or("Sleep timer".to_owned(), |l| if l == "This song" { "Stops after this song".to_owned() } else { format!("Stops in {l}") });
        let wide = if phone { 48. } else { 32. };
        let button = div()
            .id("sleep")
            .debug_selector(|| "sleep".into())
            .relative()
            .h(px(wide))
            .min_w(px(wide))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded_full()
            .cursor_pointer()
            .when(on && roomy, |d| d.px(px(10.)))
            .hot(theme::haze())
            .child(icon("moon", if phone { 20. } else { 18. }, ink))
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
            rows.push(self.own_time_row(cx));
            rows.push(self.sleep_row(10, "End of this song".into(), cx, |m, cx| m.sleep_after_song(cx)));
            if on {
                rows.push(self.sleep_row(11, "Turn off".into(), cx, |m, _| m.stay_awake()));
            }
            let card = theme::floating(div(), 20.)
                .debug_selector(|| "sleep-card".into())
                .occlude()
                .w(px(208.))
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
            deferred(div().absolute().bottom(px(if phone { 58. } else { 52. })).right(px(if phone { 0. } else { -70. })).child(super::menu::reveal(card, "sleep-in", 8.))).with_priority(1)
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
    fn your_own_time_goes_up_and_down_the_same_steps() {
        let up: Vec<u16> = std::iter::successors(Some(45), |&m| (m < 270).then(|| step(m, true))).collect();
        assert_eq!(up, [45, 50, 55, 60, 75, 90, 105, 120, 135, 150, 165, 180, 210, 240, 270]);
        let mut down: Vec<u16> = std::iter::successors(Some(270), |&m| (m > 45).then(|| step(m, false))).collect();
        down.reverse();
        assert_eq!(up, down);
        assert_eq!((step(OWN_LEAST, false), step(OWN_MOST, true)), (OWN_LEAST, OWN_MOST));
        assert_eq!([5, 60, 75].map(time_text), ["5 min", "1 h", "1 h 15 min"]);
    }

    #[test]
    fn time_left_reads_in_minutes() {
        assert_eq!(left_text(Duration::from_secs(1800)), "30 min");
        assert_eq!(left_text(Duration::from_secs(1741)), "30 min");
        assert_eq!(left_text(Duration::from_secs(12)), "1 min");
    }
}
