use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Bounds, Context, FontWeight, IntoElement, MouseButton, ParentElement, PathBuilder, Pixels, Point, Rgba, SharedString, Styled, Window,
    canvas, div, fill, point, prelude::*, size,
};

use super::player_bar::{follow_mouse, fraction, measure};
use super::settings::Tab;
use super::shell::Shell;
use super::zoom::px;
use super::{Model, label, theme};
use crate::nav::Route;
use crate::effects::{self, dsp::{BANDS, BARS, Curve, EQ_MAX, hz_word}};

const PRESETS: [(&str, Curve); 6] = [
    ("Flat", [0.; 10]),
    ("Bass boost", [6., 5., 4., 2., 0., 0., 0., 0., 0., 0.]),
    ("Vocal", [-3., -2., -1., 1., 3., 4., 4., 2., 0., -1.]),
    ("Treble boost", [0., 0., 0., 0., 0., 1., 2., 4., 5., 6.]),
    ("Electronic", [5., 4., 1., 0., -2., 1., 0., 1., 4., 5.]),
    ("Rock", [4., 3., 2., 0., -1., -1., 1., 3., 4., 4.]),
];
const KNOB: f32 = 22.;
const TRACK: f32 = 6.;
const SETTLE: f32 = 0.07;
const BOARD_H: f32 = 230.;
const SILENCE_NOTICE: Duration = Duration::from_secs(8);
const SILENCE_AGAIN: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Equalizer {
    graph: Rc<Cell<Bounds<Pixels>>>,
    band: Option<usize>,
    shown: Curve,
    drawn: Option<Instant>,
}

fn gain_at(fraction_down: f32) -> f32 {
    let db = ((1. - 2. * fraction_down) * EQ_MAX * 2.).round() / 2.;
    if db.abs() < 1. { 0. } else { db }
}

fn db_name(db: f32) -> String {
    if db > 0. { format!("+{db}") } else { db.to_string() }
}

fn down(bounds: Bounds<Pixels>, at: Point<Pixels>) -> f32 {
    let knob = px(KNOB);
    let h = f32::from(bounds.size.height - knob);
    if h <= 0. { 0.5 } else { (f32::from(at.y - bounds.origin.y - knob / 2.) / h).clamp(0., 1.) }
}

pub(super) fn faded(color: Rgba, a: f32) -> Rgba {
    Rgba { a, ..color }
}

fn wave(path: &mut PathBuilder, points: &[Point<Pixels>]) {
    for pair in points.windows(2) {
        let half = (pair[0].x + pair[1].x) / 2.;
        path.cubic_bezier_to(pair[1], point(half, pair[0].y), point(half, pair[1].y));
    }
}

impl Model {
    fn change_eq(&mut self, change: impl FnOnce(&mut Curve)) {
        change(&mut self.prefs.eq);
        self.prefs.eq_off = false;
        self.fx_changed();
    }

    pub fn fx_changed(&mut self) {
        effects::set(self.curve());
        self.arm_effects();
    }

    pub fn arm_effects(&self) {
        effects::arm(!self.plays_files() && (self.curve() != Curve::default() || self.shows_equalizer()));
    }

    fn curve(&self) -> Curve {
        if self.prefs.eq_off { Curve::default() } else { self.prefs.eq }
    }

    fn shows_equalizer(&self) -> bool {
        self.settings_tab == Tab::Sound && *self.history.current() == Route::Settings
    }

    pub fn watch_for_silence(&mut self, cx: &mut Context<Self>) {
        if !(effects::deaf() && self.playback.playing()) {
            self.deaf_since = None;
        } else if self.deaf_since.get_or_insert_with(Instant::now).elapsed() > SILENCE_NOTICE {
            self.deaf_since = Some(Instant::now() + SILENCE_AGAIN);
            self.show_notice("Rusty Player can't hear its player. Allow it under System Audio Recording in your Mac's Privacy settings".into(), cx);
        }
    }

    fn save_sound(&mut self) {
        let taken = |name: &String| self.prefs.eq_saved.iter().any(|(n, _)| n == name);
        let name = (1..).map(|n| format!("My sound {n}")).find(|n| !taken(n)).unwrap_or_default();
        self.prefs.eq_saved.push((name, self.prefs.eq));
        self.prefs.save();
    }

    fn forget_sound(&mut self) {
        let curve = self.prefs.eq;
        self.prefs.eq_saved.retain(|(_, saved)| *saved != curve);
        self.change_eq(|eq| *eq = Curve::default());
        self.prefs.save();
    }
}

impl Shell {
    fn tune_band(&mut self, band: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        let db = gain_at(down(self.equalizer.graph.get(), at));
        self.equalizer.shown[band] = db;
        self.model.update(cx, |m, cx| {
            if m.prefs.eq[band] != db || m.prefs.eq_off {
                m.change_eq(|eq| eq[band] = db);
                cx.notify();
            }
        });
    }

    fn drop_band(&mut self, cx: &mut Context<Self>) {
        if self.equalizer.band.take().is_some() {
            self.model.read(cx).prefs.save();
        }
    }

    fn settle_curve(&mut self, to: Curve, window: &Window) -> Curve {
        let eq = &mut self.equalizer;
        let passed = eq.drawn.replace(Instant::now()).map_or(1., |t| t.elapsed().as_secs_f32());
        let part = 1. - (-passed / SETTLE).exp();
        for (shown, want) in eq.shown.iter_mut().zip(to) {
            *shown += (want - *shown) * part;
            if (want - *shown).abs() < 0.02 {
                *shown = want;
            }
        }
        if eq.shown == to {
            eq.drawn = None;
        } else {
            window.request_animation_frame();
        }
        eq.shown
    }

    pub(super) fn equalizer_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (set, off, saved) = {
            let p = &self.model.read(cx).prefs;
            (p.eq, p.eq_off, p.eq_saved.clone())
        };
        let shown = self.settle_curve(set, window);
        let levels = effects::bars();
        let ink = if off { theme::text_3() } else { theme::accent() };
        let mine = saved.iter().any(|(_, curve)| *curve == set);
        let sounds: Vec<(SharedString, Curve)> = PRESETS.into_iter().map(|(name, curve)| (name.into(), curve)).chain(saved.into_iter().map(|(name, curve)| (name.into(), curve))).collect();
        let picked = sounds.iter().position(|(_, curve)| *curve == set);
        let at = picked.unwrap_or(sounds.len());

        let mut presets: Vec<(SharedString, super::pills::OnPick)> = sounds
            .into_iter()
            .map(|(name, curve)| {
                let pick: super::pills::OnPick = Box::new(cx.listener(move |this, _, _, cx| {
                    this.model.update(cx, |m, cx| {
                        m.change_eq(|eq| *eq = curve);
                        m.prefs.save();
                        cx.notify();
                    })
                }));
                (name, pick)
            })
            .collect();
        if picked.is_none() {
            presets.push(("Custom".into(), Box::new(|_, _, _| {})));
        }
        let keep = (picked.is_none() || mine && !PRESETS.iter().any(|(_, curve)| *curve == set)).then(|| {
            super::setup::quiet_button("eq-save", if mine { "Delete this sound" } else { "Save this sound" }).self_center().on_click(cx.listener(move |this, _, _, cx| {
                this.model.update(cx, |m, cx| {
                    if mine { m.forget_sound() } else { m.save_sound() }
                    cx.notify();
                });
            }))
        });
        let on = super::switch("eq-on", !off).on_click(cx.listener(|this, _, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.prefs.eq_off = !m.prefs.eq_off;
                    m.fx_changed();
                    m.prefs.save();
                    cx.notify();
                })
            }));
        let head = div()
            .min_h(px(40.))
            .flex()
            .items_center()
            .gap(px(16.))
            .child(label("Equalizer", 17., FontWeight::BOLD, theme::text()).flex_1())
            .children(keep)
            .child(on);

        let graph = canvas(|_, _, _| (), move |b, _, window, _| {
            let lane = b.size.width / BANDS.len() as f32;
            let knob = px(KNOB);
            let (top, tall) = (b.origin.y + knob / 2., b.size.height - knob);
            let y = |db: f32| top + tall * (0.5 - db / EQ_MAX / 2.);
            let bar = b.size.width / BARS as f32;
            for (i, level) in levels.into_iter().enumerate() {
                let h = b.size.height * level;
                let at = point(b.origin.x + bar * i as f32 + px(2.), b.origin.y + b.size.height - h);
                window.paint_quad(fill(Bounds::new(at, size(bar - px(4.), h)), theme::haze()).corner_radii(px(3.)));
            }
            let knobs: Vec<Point<Pixels>> = shown.iter().enumerate().map(|(i, db)| point(b.origin.x + lane * (i as f32 + 0.5), y(*db))).collect();
            for at in &knobs {
                let track = Bounds::new(point(at.x - px(TRACK) / 2., top), size(px(TRACK), tall));
                window.paint_quad(fill(track, theme::track()).corner_radii(px(TRACK / 2.)));
            }
            window.paint_quad(fill(Bounds::new(point(b.origin.x, y(0.) - px(0.5)), size(b.size.width, px(1.))), theme::track()));
            let mut ends = knobs.clone();
            ends.insert(0, point(b.origin.x, knobs[0].y));
            ends.push(point(b.origin.x + b.size.width, knobs[knobs.len() - 1].y));
            let mut area = PathBuilder::fill();
            area.move_to(point(b.origin.x, y(0.)));
            area.line_to(ends[0]);
            wave(&mut area, &ends);
            area.line_to(point(b.origin.x + b.size.width, y(0.)));
            area.close();
            if let Ok(area) = area.build() {
                window.paint_path(area, faded(ink, 0.16));
            }
            let mut line = PathBuilder::stroke(px(3.));
            line.move_to(ends[0]);
            wave(&mut line, &ends);
            if let Ok(line) = line.build() {
                window.paint_path(line, ink);
            }
            for at in knobs {
                let dot = |d: f32| Bounds::new(point(at.x - px(d / 2.), at.y - px(d / 2.)), size(px(d), px(d)));
                window.paint_quad(fill(dot(KNOB), ink).corner_radii(px(KNOB / 2.)));
                window.paint_quad(fill(dot(KNOB - 8.), theme::raised()).corner_radii(px(KNOB / 2. - 4.)));
            }
        })
        .absolute()
        .inset_0();
        let lanes = |names: [String; BANDS.len()], size: f32, color: Rgba| {
            div().flex_none().flex().children(names.map(|n| div().flex_1().flex().justify_center().child(label(n, size, FontWeight::SEMIBOLD, color))))
        };
        let board = div()
            .id("eq-board")
            .relative()
            .h(px(BOARD_H))
            .w_full()
            .cursor_pointer()
            .child(measure(&self.equalizer.graph))
            .child(graph)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    let band = ((fraction(this.equalizer.graph.get(), e.position) * BANDS.len() as f32) as usize).min(BANDS.len() - 1);
                    if e.click_count == 2 {
                        this.model.update(cx, |m, cx| {
                            m.change_eq(|eq| eq[band] = 0.);
                            m.prefs.save();
                            cx.notify();
                        });
                    } else {
                        this.equalizer.band = Some(band);
                        this.tune_band(band, e.position, cx);
                    }
                }),
            );
        super::settings::glass_card()
            .px(px(super::settings::card_x()))
            .pt(px(10.))
            .pb(px(20.))
            .gap(px(14.))
            .child(follow_mouse(cx, |this: &mut Self, at, released, cx| match this.equalizer.band {
                Some(band) if !released => this.tune_band(band, at, cx),
                _ => this.drop_band(cx),
            }))
            .child(head)
            .child(super::pills::pills("eq-presets", presets, at, 8., true, None, window))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .when(off, |d| d.opacity(0.45))
                    .child(board)
                    .child(lanes(set.map(db_name), 13., theme::text()))
                    .child(lanes(BANDS.map(hz_word), 13., theme::text_2())),
            )
            .into_any_element()
    }

    pub(super) fn spectrum_moves(&self, cx: &Context<Self>) -> bool {
        let m = self.model.read(cx);
        m.shows_equalizer() && m.playback.playing() && m.window_active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_rest_exactly_in_the_middle_and_read_well() {
        assert_eq!([gain_at(0.), gain_at(0.48), gain_at(0.25), gain_at(1.)], [EQ_MAX, 0., 6., -EQ_MAX]);
        assert_eq!(BANDS.map(hz_word), ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"]);
        assert_eq!([4.5, 0., -3.].map(db_name), ["+4.5", "0", "-3"]);
    }

    #[test]
    fn switching_the_equalizer_off_keeps_the_curve() {
        let (tx, _rx) = async_channel::unbounded();
        let mut m = Model::new(tx);
        m.change_eq(|eq| *eq = PRESETS[1].1);
        assert_eq!(m.curve(), PRESETS[1].1);
        m.prefs.eq_off = true;
        assert_eq!((m.curve(), m.prefs.eq), ([0.; 10], PRESETS[1].1));
    }

    #[test]
    fn own_sounds_are_saved_and_deleted() {
        let (tx, _rx) = async_channel::unbounded();
        let mut m = Model::new(tx);
        m.prefs = Default::default();
        for db in [1., 2.] {
            m.change_eq(|eq| eq[0] = db);
            m.save_sound();
        }
        assert_eq!(m.prefs.eq_saved.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["My sound 1", "My sound 2"]);
        m.change_eq(|eq| eq[0] = 1.);
        m.forget_sound();
        assert_eq!((m.prefs.eq_saved.len(), m.prefs.eq), (1, Curve::default()));
        m.change_eq(|eq| eq[0] = 3.);
        m.save_sound();
        assert_eq!(m.prefs.eq_saved[1].0, "My sound 1", "a free name is used again");
    }
}
