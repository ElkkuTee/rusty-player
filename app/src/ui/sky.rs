use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, Bounds, Context, Div, IntoElement, ObjectFit, ParentElement, Pixels, Render, RenderImage, Rgba, Size, Styled, Task,
    Window, canvas, div, fill, img, point, prelude::*, px, size,
};
use image::{Frame, Rgba as Pixel, RgbaImage};

use super::picture::{self, Source};
use super::theme::{self, Palette};

const FADE: Duration = Duration::from_millis(700);
const RESIZED: Duration = Duration::from_millis(150);
const TICK: Duration = Duration::from_millis(33);
const SMALLEST: u32 = 8;
const SEED: u64 = 0x5eed;
const FLIGHT: Duration = Duration::from_millis(1100);
const FLOWN: (f32, f32) = (480., 324.);
const TAIL: f32 = 220.;
const HEAD: f32 = 1.4;
const SOFT_SCALE: f32 = 0.25;
const FAR_STARS: Layer = Layer { seed: SEED, one_per: 2600., radii: (0.3, 0.8), strength: 0.55, shines: false };
const NEAR_STARS: Layer = Layer { seed: SEED + 1, one_per: 14_000., radii: (0.6, 1.4), strength: 0.9, shines: true };
const ONE_TWINKLE_PER: f32 = 42_000.;

struct Layer {
    seed: u64,
    one_per: f32,
    radii: (f32, f32),
    strength: f32,
    shines: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Glow {
    at: (f32, f32),
    reach: (f32, f32),
    colour: Rgba,
    strength: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Kind {
    Plain,
    Stars,
    Aurora,
    Gradient,
    Song,
    Picture(Source),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Scene {
    ink: Palette,
    kind: Kind,
    glows: Vec<Glow>,
    moving: bool,
}

fn washed(colour: Rgba, ink: &Palette) -> Rgba {
    if theme::is_light(ink) { theme::mix(colour, gpui::rgb(0xffffff), 0.55) } else { colour }
}

impl Scene {
    pub(super) fn new(ink: Palette, kind: Kind, moving: bool) -> Self {
        let glow = |at, reach, colour| Glow { at, reach, colour, strength: 1. };
        let glows = match kind {
            Kind::Stars => vec![glow((0.78, -0.12), (0.92, 0.66), ink.glow_near), glow((0.06, 1.12), (0.7, 0.56), ink.glow_far)],
            _ => Vec::new(),
        };
        Self { ink, kind, glows, moving }
    }

    pub(super) fn lit(mut self, colour: Rgba, strength: f32) -> Self {
        if matches!(self.kind, Kind::Stars | Kind::Aurora | Kind::Gradient) {
            self.glows.push(Glow { at: (0.36, -0.06), reach: (0.74, 0.68), colour: washed(colour, &self.ink), strength });
        }
        self
    }

    pub(super) fn song(ink: Palette, tint: Rgba) -> Self {
        let glows = vec![
            Glow { at: (0.28, 0.16), reach: (0.8, 0.74), colour: washed(tint, &ink), strength: 0.42 },
            Glow { at: (0.86, 0.94), reach: (0.66, 0.6), colour: ink.song_far, strength: 0.26 },
        ];
        Self { ink, kind: Kind::Song, glows, moving: false }
    }

    fn starry(&self) -> bool {
        self.kind == Kind::Stars && !theme::is_light(&self.ink)
    }
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn chance() -> f32 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    Dice(now.as_nanos() as u64).roll()
}

fn falloff(distance_squared: f32) -> f32 {
    (1. - distance_squared).max(0.).powi(2)
}

fn pixel(c: Rgba, grain: f32) -> Pixel<u8> {
    let part = |v: f32| (v * 255. + grain) as u8;
    Pixel([part(c.b), part(c.g), part(c.r), part(c.a)])
}

fn dab(sheet: &mut RgbaImage, x: i32, y: i32, colour: Rgba, amount: f32) {
    let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else { return };
    let Some(Pixel(under)) = sheet.get_pixel_mut_checked(x, y) else { return };
    let amount = amount.clamp(0., 1.);
    if under[3] < 255 {
        *under = pixel(Rgba { a: amount.max(f32::from(under[3]) / 255.), ..colour }, 0.5).0;
        return;
    }
    for (channel, over) in under.iter_mut().zip([colour.b, colour.g, colour.r]) {
        *channel = (f32::from(*channel) + (over * 255. - f32::from(*channel)) * amount).round() as u8;
    }
}

fn star(sheet: &mut RgbaImage, at: (f32, f32), radius: f32, colour: Rgba, strength: f32, shines: bool) {
    let reach = if shines { radius * 5. } else { radius + 1. };
    let (left, right) = ((at.0 - reach).floor() as i32, (at.0 + reach).ceil() as i32);
    let (top, bottom) = ((at.1 - reach).floor() as i32, (at.1 + reach).ceil() as i32);
    for y in top..=bottom {
        for x in left..=right {
            let away = (x as f32 + 0.5 - at.0).hypot(y as f32 + 0.5 - at.1);
            let body = (radius + 0.5 - away).clamp(0., 1.) * (radius * 2.).min(1.);
            let shine = if shines { falloff((away / reach).powi(2)).powi(2) * 0.4 } else { 0. };
            dab(sheet, x, y, colour, strength * body.max(shine));
        }
    }
}

fn star_colour(ink: &Palette, chance: f32) -> Rgba {
    match chance {
        t if t < 0.25 => ink.star,
        t if t < 0.33 => ink.accent_hi,
        _ if theme::is_light(ink) => ink.star,
        _ => gpui::rgb(0xffffff),
    }
}

fn scatter(sheet: &mut RgbaImage, scale: f32, ink: &Palette, wanted: impl Fn(usize) -> bool) {
    let area = (sheet.width() * sheet.height()) as f32 / (scale * scale);
    for layer in [FAR_STARS, NEAR_STARS] {
        let mut dice = Dice(layer.seed << 32);
        for i in 0..(area / layer.one_per) as usize {
            let at = (dice.roll() * sheet.width() as f32, dice.roll() * sheet.height() as f32);
            let radius = layer.radii.0 + dice.roll() * (layer.radii.1 - layer.radii.0);
            let light = layer.strength * (0.35 + dice.roll() * 0.65);
            let colour = star_colour(ink, dice.roll());
            if wanted(i) {
                star(sheet, at, radius * scale, colour, light, layer.shines && radius > layer.radii.1 * 0.75);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Twinkle {
    at: (f32, f32),
    radius: f32,
    colour: Rgba,
    beat: f32,
    from: f32,
}

impl Twinkle {
    fn light(&self, clock: f32) -> f32 {
        (0.5 + 0.5 * wave(clock, self.beat, self.from)).powi(3)
    }
}

fn twinkles(ink: &Palette, area: f32) -> Vec<Twinkle> {
    let mut dice = Dice(SEED + 2);
    (0..(area / ONE_TWINKLE_PER) as usize)
        .map(|_| Twinkle {
            at: (dice.roll(), dice.roll()),
            radius: 0.7 + dice.roll() * 0.7,
            colour: star_colour(ink, dice.roll()),
            beat: 3. + dice.roll() * 4.5,
            from: dice.roll(),
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Curtain {
    edge: f32,
    waves: [(f32, f32, f32); 2],
    tall: f32,
    colour: Rgba,
    strength: f32,
    seed: f32,
}

fn curtains(ink: &Palette) -> [Curtain; 3] {
    let calm = if theme::is_light(ink) { 0.8 } else { 1. };
    [
        Curtain { edge: 0.5, waves: [(0.09, 0.9, 0.62), (0.03, 2.3, 0.1)], tall: 0.3, colour: theme::mix(ink.glow_far, ink.glow_near, 0.3), strength: 0.85 * calm, seed: 5.1 },
        Curtain { edge: 0.34, waves: [(0.08, 0.7, 0.05), (0.035, 1.9, 0.4)], tall: 0.2, colour: ink.accent, strength: 0.22 * calm, seed: 1.7 },
        Curtain { edge: 0.6, waves: [(0.06, 1.1, 0.3), (0.025, 2.9, 0.75)], tall: 0.24, colour: ink.lilac_far, strength: 0.12 * calm, seed: 9.4 },
    ]
}

impl Curtain {
    fn partner(self) -> Self {
        let [(a, b, from), (c, d, then)] = self.waves;
        Self { waves: [(a, b, from + 0.09), (c, d, then + 0.35)], seed: self.seed + 2.9, ..self }
    }

    fn light(&self, u: f32, v: f32) -> f32 {
        let edge = self.edge + self.waves.iter().map(|&(high, often, from)| high * (TAU * (often * u + from)).sin()).sum::<f32>();
        let up = edge - v;
        let body = if up < 0. { (-(up / 0.045).powi(2)).exp() } else { (-(up / self.tall).powi(2)).exp() };
        let rays = 0.5 + 0.24 * (u * 47. + self.seed).sin() + 0.16 * (u * 101. + self.seed * 2.3).sin() + 0.1 * (u * 173. + self.seed * 4.1).sin();
        let ray = 1. - (1. - rays) * (up / self.tall).clamp(0., 1.) * 0.75;
        self.strength * body * ray
    }
}

fn soft_sheet(width: u32, height: u32, colour: Rgba, light: impl Fn(f32, f32) -> f32) -> RgbaImage {
    let small = |v: u32| ((v as f32 * SOFT_SCALE) as u32).max(SMALLEST);
    let (width, height) = (small(width), small(height));
    let mut grain = Dice(SEED);
    RgbaImage::from_fn(width, height, |x, y| {
        let light = light((x as f32 + 0.5) / width as f32, (y as f32 + 0.5) / height as f32);
        let Pixel([b, g, r, _]) = pixel(colour, 0.5);
        Pixel([b, g, r, (light.clamp(0., 1.) * 255. + grain.roll()) as u8])
    })
}

#[derive(Clone, Debug, PartialEq)]
enum Motion {
    Drift { speed: f32, beat: f32, from: f32 },
    Sway { span: (f32, f32), grow: f32, period: f32, from: f32, least: f32, beat: f32 },
    Frames(Vec<f32>),
}

struct Painted {
    still: RgbaImage,
    parts: Vec<(Vec<RgbaImage>, Motion)>,
    twinkles: Vec<Twinkle>,
}

fn cloud(colour: Rgba, strength: f32, at: (f32, f32), reach: (f32, f32), width: u32, height: u32) -> RgbaImage {
    soft_sheet(width, height, colour, |u, v| strength * falloff(((u - at.0) / reach.0).powi(2) + ((v - at.1) / reach.1).powi(2)))
}

fn paint(scene: &Scene, width: u32, height: u32, scale: f32) -> Painted {
    let ink = &scene.ink;
    let moving = scene.moving;
    let curtains = curtains(ink);
    let mut grain = Dice(SEED);
    let (top, low) = if scene.kind == Kind::Song { (ink.song_top, ink.song_low) } else { (ink.sky_top, ink.sky_low) };
    let ground = |u: f32, v: f32| {
        let mut colour = theme::mix(top, low, v);
        if scene.kind == Kind::Gradient && !moving {
            let along = ((u - 0.5) * 0.643 + (v - 0.5) * 0.766) / 1.409 + 0.5;
            colour = if along < 0.48 { theme::mix(ink.glow_near, ink.sky_top, along / 0.48) } else { theme::mix(ink.sky_top, ink.glow_far, (along - 0.48) / 0.52) };
        }
        for g in &scene.glows {
            let away = ((u - g.at.0) / g.reach.0).powi(2) + ((v - g.at.1) / g.reach.1).powi(2);
            colour = theme::mix(colour, g.colour, falloff(away) * g.strength);
        }
        if scene.kind == Kind::Aurora && !moving {
            for c in &curtains {
                colour = theme::mix(colour, Rgba { a: 1., ..c.colour }, c.light(u, v));
            }
        }
        colour
    };
    let mut still = RgbaImage::from_fn(width, height, |x, y| {
        let colour = ground((x as f32 + 0.5) / width as f32, (y as f32 + 0.5) / height as f32);
        pixel(Rgba { a: 1., ..colour }, grain.roll())
    });
    let (mut parts, mut sparks) = (Vec::new(), Vec::new());
    match &scene.kind {
        Kind::Plain | Kind::Song => {}
        Kind::Stars if moving => {
            scatter(&mut still, scale, ink, |i| i % 3 == 2);
            for (colour, at, from) in [(ink.glow_near, (0.7, 0.3), 0.), (ink.glow_far, (0.26, 0.74), 0.45)] {
                let sheet = cloud(colour, 0.55, at, (0.46, 0.5), width, height);
                parts.push((vec![sheet], Motion::Sway { span: (0.16, 0.12), grow: 0.25, period: 36., from, least: 0.35, beat: 17. }));
            }
            for (group, speed, beat) in [(0, 5., 8.), (1, 9., 5.5)] {
                let mut sheet = RgbaImage::from_pixel(width, height, pixel(ink.star.opacity(0.), 0.));
                scatter(&mut sheet, scale, ink, |i| i % 3 == group);
                parts.push((vec![sheet], Motion::Drift { speed, beat, from: group as f32 * 0.5 }));
            }
            sparks = twinkles(ink, (width * height) as f32 / (scale * scale));
        }
        Kind::Stars => scatter(&mut still, scale, ink, |_| true),
        Kind::Aurora if moving => {
            for (n, first) in curtains.into_iter().enumerate() {
                for (turn, c) in [(0., first), (0.5, first.partner())] {
                    let (n, sheet) = (n as f32, soft_sheet(width, height, c.colour, |u, v| 0.88 * c.light(u, v)));
                    let motion = Motion::Sway { span: (0.12 + 0.02 * n, 0.04), grow: 0.16, period: 28. + 6. * n, from: 0.3 * n + turn, least: 0.12, beat: 13. + 2.5 * n };
                    parts.push((vec![sheet], motion));
                }
            }
        }
        Kind::Aurora => {}
        Kind::Gradient if moving => {
            let blend = theme::mix(ink.glow_near, ink.lilac_far, 0.45);
            for (colour, strength, at, period, from) in [(ink.glow_near, 1., (0.12, 0.05), 25., 0.), (ink.glow_far, 1., (0.9, 0.95), 31., 0.4), (blend, 0.32, (0.82, 0.18), 38., 0.7)] {
                let sheet = cloud(colour, strength, at, (0.8, 0.88), width, height);
                parts.push((vec![sheet], Motion::Sway { span: (0.24, 0.2), grow: 0.25, period, from, least: 0.7, beat: period * 0.45 }));
            }
        }
        Kind::Gradient => {}
        Kind::Picture(source) => match picture::load(source, width, height) {
            picture::Loaded::Still(sheet) if moving && source.sways() => parts.push((vec![sheet], Motion::Sway { span: (0.09, 0.09), grow: 0.14, period: 36., from: 0., least: 1., beat: 1. })),
            picture::Loaded::Still(sheet) => still = sheet,
            picture::Loaded::Frames(sheets, ends) if moving => parts.push((sheets, Motion::Frames(ends))),
            picture::Loaded::Frames(sheets, _) => still = sheets.into_iter().next().unwrap_or(still),
            picture::Loaded::Nothing => {}
        },
    }
    Painted { still, parts, twinkles: sparks }
}

type Sheet = Arc<RenderImage>;

struct Sheets {
    still: Sheet,
    parts: Vec<(Sheet, Motion)>,
    twinkles: Arc<[Twinkle]>,
}

fn sheet_of(frames: Vec<RgbaImage>) -> Sheet {
    Arc::new(RenderImage::new(frames.into_iter().map(Frame::new).collect::<Vec<_>>()))
}

fn wave(clock: f32, period: f32, from: f32) -> f32 {
    (TAU * (clock / period + from)).sin()
}

impl Motion {
    fn sway(&self, clock: f32) -> (f32, f32, f32, f32) {
        let Motion::Sway { span, grow, period, from, .. } = self else { return (0., 0., 1., 1.) };
        let more = grow * (0.5 + 0.5 * wave(clock, period * 0.83, from + 0.1));
        let (w, h) = (1. + 2. * span.0 + more, 1. + 2. * span.1 + more);
        let shift = |long: f32, period: f32, from: f32| (long - 1.) / 2. * (wave(clock, period, from) - 1.);
        (shift(w, *period, *from), shift(h, period * 1.37, from + 0.25), w, h)
    }
}

fn frame_at(ends: &[f32], clock: f32) -> usize {
    let long = ends.last().copied().unwrap_or(0.);
    let at = if long > 0. { clock % long } else { 0. };
    ends.iter().position(|&end| at < end).unwrap_or(0)
}

impl From<Painted> for Sheets {
    fn from(p: Painted) -> Self {
        Self {
            still: sheet_of(vec![p.still]),
            parts: p.parts.into_iter().map(|(frames, motion)| (sheet_of(frames), motion)).collect(),
            twinkles: p.twinkles.into(),
        }
    }
}

impl Sheets {
    fn drop_all(self, cx: &mut gpui::App) {
        for image in std::iter::once(self.still).chain(self.parts.into_iter().map(|(image, _)| image)) {
            cx.drop_image(image, None);
        }
    }

    fn draw(&self, clock: f32, room: Size<Pixels>, scale: f32) -> Div {
        let whole = |image: &Sheet| img(image.clone()).absolute().inset_0().size_full().object_fit(ObjectFit::Fill);
        let mut all = div().absolute().inset_0().overflow_hidden().child(whole(&self.still));
        let (wide, high) = (f32::from(room.width), f32::from(room.height));
        for (image, motion) in &self.parts {
            let placed = |x: f32, y: f32, w: f32, h: f32, light: f32| {
                let picture = img(image.clone()).size_full().object_fit(ObjectFit::Fill);
                div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).opacity(light).child(picture)
            };
            match motion {
                Motion::Drift { speed, beat, from } => {
                    let light = 0.72 + 0.28 * wave(clock, *beat, *from);
                    let gone = (speed * clock * scale).rem_euclid(wide * scale);
                    for (step, share) in [(gone.floor(), 1. - gone.fract()), (gone.floor() + 1., gone.fract())] {
                        let x = -step / scale;
                        all = all.child(placed(x, 0., wide, high, light * share)).child(placed(x + wide, 0., wide, high, light * share));
                    }
                }
                Motion::Sway { least, beat, from, .. } => {
                    let light = least + (1. - least) * (0.5 + 0.5 * wave(clock, *beat, *from));
                    let (x, y, w, h) = motion.sway(clock);
                    all = all.child(placed(x * wide, y * high, w * wide, h * high, light));
                }
                Motion::Frames(ends) => {
                    let (image, at) = (image.clone(), frame_at(ends, clock));
                    all = all.child(
                        canvas(|_, _, _| (), move |b, _, window, _| {
                            let _ = window.paint_image(b, b, Default::default(), image, at, false);
                        })
                        .absolute()
                        .inset_0()
                        .size_full(),
                    );
                }
            }
        }
        let sparks = (!self.twinkles.is_empty()).then(|| {
            let twinkles = self.twinkles.clone();
            canvas(|_, _, _| (), move |b, _, window, _| twinkles.iter().for_each(|t| t.draw(clock, b, window))).absolute().inset_0().size_full()
        });
        all.children(sparks)
    }
}

#[derive(Default)]
pub(super) struct Sky {
    asked: Option<(Scene, u32, u32)>,
    dim: f32,
    shown: Option<Sheets>,
    before: Option<Sheets>,
    seq: usize,
    clock: f32,
    shot: Option<Shot>,
    work: Option<Task<()>>,
    ticker: Option<Task<()>>,
}

impl Sky {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            for seq in 0.. {
                let Ok(often) = this.read_with(cx, |sky: &Self, _| sky.asked.as_ref().is_some_and(|(s, ..)| s.moving)) else { break };
                cx.background_executor().timer(Shot::pause(often)).await;
                let Ok(flies) = this.update(cx, |sky, cx| sky.shoot(seq, cx)) else { break };
                if flies {
                    cx.background_executor().timer(Shot::LASTS).await;
                    this.update(cx, |sky, cx| {
                        sky.shot = None;
                        cx.notify();
                    })
                    .ok();
                }
            }
        })
        .detach();
        Self::default()
    }

    fn shoot(&mut self, seq: usize, cx: &mut Context<Self>) -> bool {
        let starry = self.asked.as_ref().is_some_and(|(scene, ..)| scene.starry());
        if starry && cx.active_window().is_some() && !cx.reduce_motion() {
            self.shot = Some(Shot::new(seq));
            cx.notify();
        }
        self.shot.is_some()
    }

    pub(super) fn ask(&mut self, scene: Scene, dim: f32, room: Size<Pixels>, scale: f32, cx: &mut Context<Self>) {
        self.dim = dim;
        let scale = if cfg!(test) { 0.02 } else { scale };
        let across = |v: Pixels| (f32::from(v) * scale).round() as u32;
        let (width, height) = (across(room.width), across(room.height));
        if width < SMALLEST || height < SMALLEST {
            return;
        }
        let asked = Some((scene.clone(), width, height));
        if self.asked == asked {
            return;
        }
        let resized = self.asked.as_ref().is_some_and(|(s, ..)| *s == scene) && self.shown.is_some();
        self.asked = asked;
        self.work = Some(cx.spawn(async move |this, cx| {
            if resized {
                cx.background_executor().timer(RESIZED).await;
            }
            let painted = cx.background_executor().spawn(async move { Sheets::from(paint(&scene, width, height, scale)) }).await;
            let swapped = this.update(cx, |sky, cx| {
                sky.seq += 1;
                let last = sky.shown.replace(painted);
                if let Some(old) = std::mem::replace(&mut sky.before, last) {
                    old.drop_all(cx);
                }
                cx.notify();
            });
            if swapped.is_err() {
                return;
            }
            cx.background_executor().timer(FADE + RESIZED).await;
            this.update(cx, |sky, cx| {
                if let Some(old) = sky.before.take() {
                    old.drop_all(cx);
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    fn keep_time(&mut self, window: &Window, cx: &mut Context<Self>) {
        let moves = self.shown.as_ref().is_some_and(|s| !s.parts.is_empty());
        if !moves || !window.is_window_active() || cx.reduce_motion() {
            self.ticker = None;
        } else if self.ticker.is_none() {
            self.ticker = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    if this.update(cx, |sky, cx| sky.tick(cx)).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let was = self.clock;
        self.clock += TICK.as_secs_f32();
        let same_frame = |(_, motion): &(Sheet, Motion)| matches!(motion, Motion::Frames(ends) if frame_at(ends, was) == frame_at(ends, self.clock));
        if !self.shown.as_ref().is_some_and(|s| s.parts.iter().all(same_frame)) {
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(super) fn is_moving(&self) -> bool {
        self.ticker.is_some()
    }
}

impl Render for Sky {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.keep_time(window, cx);
        let (room, scale) = (window.viewport_size(), window.scale_factor());
        let under = self.before.as_ref().map(|s| s.draw(self.clock, room, scale));
        let over = self.shown.as_ref().map(|s| s.draw(self.clock, room, scale).with_animation(("sky", self.seq), Animation::new(FADE), |el, t| el.opacity(t)));
        let dim = (self.dim > 0.).then(|| div().absolute().inset_0().bg(theme::base().opacity(self.dim)));
        div().size_full().relative().overflow_hidden().children(under).children(over).children(dim).children(self.shot.map(Shot::draw))
    }
}

#[derive(Clone, Copy)]
struct Shot {
    seq: usize,
    from: (f32, f32),
}

impl Shot {
    const LASTS: Duration = Duration::from_millis(1200);

    fn new(seq: usize) -> Self {
        Self { seq, from: (0.55 + chance() * 0.45, chance() * 0.35) }
    }

    fn pause(often: bool) -> Duration {
        Duration::from_secs_f32(if often { 5. + chance() * 8. } else { 20. + chance() * 20. })
    }

    fn draw(self) -> AnyElement {
        let from = self.from;
        div()
            .absolute()
            .inset_0()
            .with_animation(("shot", self.seq), Animation::new(FLIGHT).with_easing(|t| t * t), move |el, t| {
                el.child(canvas(|_, _, _| (), move |b, _, window, _| trail(b, from, t, window)).size_full())
            })
            .into_any_element()
    }
}

impl Twinkle {
    fn draw(&self, clock: f32, b: Bounds<Pixels>, window: &mut Window) {
        let light = self.light(clock);
        if light < 0.03 {
            return;
        }
        let middle = point(b.origin.x + b.size.width * self.at.0, b.origin.y + b.size.height * self.at.1);
        let body = Bounds::centered_at(middle, size(px(self.radius * 2.), px(self.radius * 2.)));
        window.paint_drop_shadows(body, gpui::Corners::all(px(self.radius)), &[theme::glow(self.colour, 0.6 * light, 5.)]);
        window.paint_quad(fill(body, self.colour.opacity(light)).corner_radii(px(self.radius)));
    }
}

fn trail(b: Bounds<Pixels>, from: (f32, f32), t: f32, window: &mut Window) {
    let long = FLOWN.0.hypot(FLOWN.1);
    let along = (-FLOWN.0 / long, FLOWN.1 / long);
    let bright = (t * PI).sin().max(0.);
    let head = (f32::from(b.size.width) * from.0 - FLOWN.0 * t, f32::from(b.size.height) * from.1 + FLOWN.1 * t);
    let tail = TAIL * bright;
    if tail < 1. {
        return;
    }
    let at = |back: f32, aside: f32| {
        point(b.origin.x + px(head.0 - along.0 * back - along.1 * aside), b.origin.y + px(head.1 - along.1 * back + along.0 * aside))
    };
    let mut shape = gpui::PathBuilder::fill();
    shape.move_to(at(0., HEAD));
    shape.line_to(at(tail, 0.));
    shape.line_to(at(0., -HEAD));
    shape.close();
    if let Ok(shape) = shape.build() {
        let angle = 90. - FLOWN.1.atan2(FLOWN.0).to_degrees();
        let stops = (gpui::linear_color_stop(theme::accent_hi().opacity(0.9 * bright), 0.), gpui::linear_color_stop(theme::accent().opacity(0.), 1.));
        window.paint_path(shape, gpui::linear_gradient(angle, stops.0, stops.1));
    }
    let tip = Bounds::centered_at(at(0., 0.), size(px(HEAD * 2.), px(HEAD * 2.)));
    window.paint_drop_shadows(tip, gpui::Corners::all(px(HEAD)), &[theme::glow(theme::accent(), 0.8 * bright, 7.)]);
    window.paint_quad(fill(tip, gpui::white().opacity(bright)).corner_radii(px(HEAD)));
}

pub(super) fn thumbnail(scene: &Scene, width: u32, height: u32) -> Sheet {
    sheet_of(vec![paint(scene, width, height, 0.5).still])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Theme;
    use gpui::rgb;

    fn light(p: &Pixel<u8>) -> u32 {
        p.0[..3].iter().map(|&c| u32::from(c)).sum()
    }

    fn still(theme: Theme, kind: Kind) -> Scene {
        Scene::new(theme::palette(theme, None), kind, false)
    }

    fn at_time(painted: &Painted, clock: f32) -> RgbaImage {
        let mut sheet = painted.still.clone();
        let (wide, high) = (sheet.width() as f32, sheet.height() as f32);
        for (frames, motion) in &painted.parts {
            let part = &frames[0];
            let ((x, y, w, h), light) = match motion {
                Motion::Drift { speed, beat, from } => ((-(speed * clock / wide).fract(), 0., 1., 1.), 0.72 + 0.28 * wave(clock, *beat, *from)),
                Motion::Sway { least, beat, from, .. } => (motion.sway(clock), least + (1. - least) * (0.5 + 0.5 * wave(clock, *beat, *from))),
                Motion::Frames(_) => ((0., 0., 1., 1.), 1.),
            };
            assert!(matches!(motion, Motion::Drift { .. }) || (x <= 0. && y <= 0. && x + w >= 1. && y + h >= 1.), "an edge shows at {clock}");
            for (px, py, under) in sheet.enumerate_pixels_mut() {
                let across = ((px as f32 + 0.5) / wide - x) / w;
                let down = ((py as f32 + 0.5) / high - y) / h;
                let at = |t: f32, long: u32| ((t.fract() * long as f32) as u32).min(long - 1);
                let over = part.get_pixel(at(across, part.width()), at(down, part.height())).0;
                let amount = f32::from(over[3]) / 255. * light;
                for (below, above) in under.0.iter_mut().zip(over).take(3) {
                    *below = (f32::from(*below) + (f32::from(above) - f32::from(*below)) * amount) as u8;
                }
            }
        }
        for t in &painted.twinkles {
            star(&mut sheet, (t.at.0 * wide, t.at.1 * high), t.radius * 0.7, t.colour, t.light(clock), true);
        }
        sheet
    }

    fn picture(scene: &Scene, width: u32, height: u32) -> RgbaImage {
        paint(scene, width, height, 1.).still
    }

    #[test]
    fn a_glow_fades_out_evenly() {
        assert_eq!(falloff(0.), 1.);
        assert_eq!(falloff(1.), 0.);
        assert_eq!(falloff(4.), 0.);
        let steps: Vec<f32> = (0..=20).map(|i| falloff((i as f32 / 20.).powi(2))).collect();
        assert!(steps.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 0.1));
    }

    #[test]
    fn the_night_is_dark_blue_and_the_same_every_time() {
        let night = picture(&still(Theme::Night, Kind::Stars), 160, 100);
        assert_eq!(night, picture(&still(Theme::Night, Kind::Stars), 160, 100));
        let plain = picture(&still(Theme::Night, Kind::Plain), 160, 100);
        assert!(plain.pixels().all(|p| p.0[0] >= p.0[2] && light(p) < 260 && p.0[3] == 255));
        assert!(night.pixels().zip(plain.pixels()).any(|(a, b)| light(a) > light(b) + 60), "no stars");
    }

    #[test]
    fn a_page_lends_the_sky_its_colour() {
        let lit = picture(&still(Theme::Night, Kind::Stars).lit(rgb(0xc02020), 0.6), 100, 100);
        let plain = picture(&still(Theme::Night, Kind::Stars), 100, 100);
        assert!(lit.get_pixel(36, 4).0[2] > plain.get_pixel(36, 4).0[2] + 60);
        assert_eq!(lit.get_pixel(50, 95), plain.get_pixel(50, 95), "the bottom stays dark");
        assert_eq!(still(Theme::Night, Kind::Plain).lit(rgb(0xc02020), 0.6), still(Theme::Night, Kind::Plain), "plain stays plain");
    }

    #[test]
    fn a_song_colours_its_corner() {
        let red = picture(&Scene::song(theme::palette(Theme::Night, None), rgb(0xc02020)), 100, 100);
        let (near, far) = (red.get_pixel(28, 16).0, red.get_pixel(97, 40).0);
        assert!(near[2] > far[2] + 30, "{near:?} {far:?}");
    }

    #[test]
    fn words_can_be_read_on_every_background() {
        let mut faint = Vec::new();
        for &theme in Theme::ALL {
            for kind in [Kind::Plain, Kind::Aurora, Kind::Gradient] {
                let scene = still(theme, kind.clone());
                let animated = paint(&Scene { moving: true, ..scene.clone() }, 96, 60, 1.);
                let moments = [0., 4., 9., 15., 22., 31.].map(|clock| at_time(&animated, clock));
                for (moment, sheet) in std::iter::once(picture(&scene, 96, 60)).chain(moments).enumerate() {
                    let mut worst: Vec<f32> = sheet
                        .pixels()
                        .map(|p| {
                            let [b, g, r, _] = p.0.map(|v| f32::from(v) / 255.);
                            theme::contrast(Rgba { r, g, b, a: 1. }, scene.ink.soft)
                        })
                        .collect();
                    worst.sort_by(f32::total_cmp);
                    let found = worst[worst.len() / 50];
                    if found < 4. {
                        faint.push(format!("{} on {kind:?}, picture {moment}, is only {found:.2}", theme.name()));
                    }
                }
            }
        }
        assert!(faint.is_empty(), "{}", faint.join("\n"));
    }

    #[test]
    fn moving_scenes_split_into_layers_that_can_be_seen_through() {
        for (kind, layers) in [(Kind::Stars, 4), (Kind::Aurora, 6), (Kind::Gradient, 3), (Kind::Plain, 0)] {
            let scene = Scene { moving: true, ..still(Theme::Night, kind.clone()) };
            let painted = paint(&scene, 400, 240, 1.);
            assert_eq!(painted.parts.len(), layers, "{kind:?}");
            assert_eq!(!painted.twinkles.is_empty(), kind == Kind::Stars);
            assert!(painted.still.pixels().all(|p| p.0[3] == 255));
            for (frames, _) in &painted.parts {
                assert!(frames[0].pixels().any(|p| p.0[3] < 40) && frames[0].pixels().any(|p| p.0[3] > 25), "{kind:?}");
            }
        }
    }

    #[test]
    fn pictures_that_move_loop() {
        let ends = [0.1, 0.3, 0.6];
        assert_eq!([0., 0.09, 0.15, 0.59, 0.61, 0.75, 1.25].map(|t| frame_at(&ends, t)), [0, 0, 1, 2, 0, 1, 0]);
        assert_eq!(frame_at(&[], 3.), 0);
    }

    #[test]
    #[ignore = "writes pictures to look at"]
    fn draws_every_background_to_look_at() {
        let Some(folder) = std::env::var_os("SKY_FOLDER").map(std::path::PathBuf::from) else { return };
        let (wide, high) = (480, 300);
        let kinds = [Kind::Stars, Kind::Aurora, Kind::Gradient, Kind::Plain];
        let mut board = RgbaImage::new(wide * kinds.len() as u32, high * 8);
        for (row, &theme) in Theme::ALL.iter().take(8).enumerate() {
            for (column, kind) in kinds.iter().enumerate() {
                let mut sheet = paint(&still(theme, kind.clone()), wide, high, 0.5).still;
                sheet.pixels_mut().for_each(|p| p.0.swap(0, 2));
                image::imageops::replace(&mut board, &sheet, i64::from(column as u32 * wide), i64::from(row as u32 * high));
            }
        }
        board.save(folder.join("backgrounds.png")).unwrap();
        for (kind, name) in [(Kind::Stars, "stars"), (Kind::Aurora, "aurora"), (Kind::Gradient, "gradient")] {
            let mut film = RgbaImage::new(wide * 4, high * 3);
            for (row, theme) in [Theme::Night, Theme::Aurora, Theme::Daylight].into_iter().enumerate() {
                let animated = paint(&Scene { moving: true, ..still(theme, kind.clone()) }, wide, high, 0.5);
                for column in 0..4 {
                    let mut sheet = at_time(&animated, column as f32 * 5.);
                    sheet.pixels_mut().for_each(|p| p.0.swap(0, 2));
                    image::imageops::replace(&mut film, &sheet, i64::from(column * wide), i64::from(row as u32 * high));
                }
            }
            film.save(folder.join(format!("{name}.png"))).unwrap();
        }
    }
}
