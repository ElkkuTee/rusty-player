use std::cell::{Cell, RefCell};

use gpui::{BoxShadow, Rgba, SharedString, Styled, rgb, rgba};

use super::zoom::px;
use engine::look::Theme;

macro_rules! inks {
    ($($name:ident),+; $($hue:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Palette {
            $(pub $name: Rgba,)+
            $(pub $hue: Rgba),+
        }

        impl Palette {
            pub fn towards(self, goal: Self, t: f32) -> Self {
                if t >= 1. {
                    return goal;
                }
                Self { $($name: mix(self.$name, goal.$name, t),)+ $($hue: mix(self.$hue, goal.$hue, t)),+ }
            }
        }

        $(pub fn $name() -> Rgba {
            NOW.with(|p| p.get().$name)
        })+
    };
}

inks!(
    base, panel, raised, selected, card, bar, track, text, soft, text_2, text_3, accent, accent_hi, on_accent, liked, danger_text, selection, well, line, haze, key,
    shine, liquid_top, liquid_low, float_top, float_low, lilac_near, lilac_far;
    sky_top, sky_low, glow_near, glow_far, song_top, song_low, song_far, star,
);

struct Seed {
    top: u32,
    low: u32,
    raised: u32,
    text: u32,
    soft: u32,
    accent: u32,
    on_accent: u32,
    near: u32,
    far: u32,
    tint: u32,
}

const fn seed(c: [u32; 10]) -> Seed {
    let [top, low, raised, text, soft, accent, on_accent, near, far, tint] = c;
    Seed { top, low, raised, text, soft, accent, on_accent, near, far, tint }
}

const AURORA: Seed = seed([0x07201f, 0x04110f, 0x17443f, 0xebfaf4, 0x9cc2b7, 0x8ff0c4, 0x04211a, 0x0f5f55, 0x3b2c80, 0x8ff0d8]);
const EMBER: Seed = seed([0x1f100b, 0x100806, 0x4d281c, 0xfff1e8, 0xd0ab9b, 0xffb27a, 0x2a1006, 0x7a2f16, 0x541a2c, 0xffb894]);
const ROSEWOOD: Seed = seed([0x200d1a, 0x12070e, 0x4c213d, 0xffeef5, 0xd1a6bc, 0xffb3c7, 0x2b0a1a, 0x73204b, 0x401f66, 0xffb0d6]);
const DEEP_SEA: Seed = seed([0x04192b, 0x020c17, 0x123f60, 0xe8f6ff, 0x93b7cd, 0x7fd8ff, 0x03192a, 0x0c5180, 0x0a4250, 0x8cd2ff]);
const MOSS: Seed = seed([0x111a10, 0x090e08, 0x30442a, 0xf3f8ea, 0xadbd9c, 0xcfe58c, 0x141c08, 0x36542a, 0x1f4238, 0xcbe6a8]);
const MONO: Seed = seed([0x0c0c0c, 0x000000, 0x2b2b2b, 0xffffff, 0xa8a8a8, 0xffffff, 0x000000, 0x262626, 0x1a1a1a, 0xffffff]);

const WHITE: u32 = 0xffffff;

fn night() -> Palette {
    Palette {
        base: rgb(0x070b16),
        panel: rgb(0x0b1126),
        raised: rgb(0x16203d),
        selected: rgb(0x1f2b52),
        card: rgb(0x111830),
        bar: rgb(0x0e1530),
        track: rgba(0x9db2ff2e),
        text: rgb(0xeef1fb),
        soft: rgb(0xb7c1dc),
        text_2: rgb(0x9aa6c4),
        text_3: rgb(0x8793b3),
        accent: rgb(0xf2e3a9),
        accent_hi: rgb(0xf7ecc4),
        on_accent: rgb(0x0b1126),
        liked: rgb(0x4d3a99),
        danger_text: rgb(0xff8c9b),
        selection: rgba(0xf2e3a94d),
        well: rgba(0x070b168c),
        line: rgba(0x9db2ff17),
        haze: rgba(0x9db2ff1c),
        key: rgba(0x9db2ff29),
        shine: rgba(0xffffff30),
        liquid_top: rgba(0x26325c8c),
        liquid_low: rgba(0x0e153080),
        float_top: rgba(0x283465f5),
        float_low: rgba(0x111a3af5),
        lilac_near: rgba(0x6c7dff4d),
        lilac_far: rgba(0x9db2ff12),
        sky_top: rgb(0x0a1126),
        sky_low: rgb(0x070b16),
        glow_near: rgb(0x1d2c5c),
        glow_far: rgb(0x1b1646),
        song_top: rgb(0x0c1430),
        song_low: rgb(0x080d1d),
        song_far: rgb(0x5b4bd6),
        star: rgb(0xcfd8ff),
    }
}

fn dark(s: &Seed) -> Palette {
    let [top, low, raised, text, soft, accent, on_accent, near, far, tint] =
        [s.top, s.low, s.raised, s.text, s.soft, s.accent, s.on_accent, s.near, s.far, s.tint].map(rgb);
    let white = rgb(WHITE);
    let step = |t: f32| mix(top, raised, t);
    Palette {
        base: low,
        panel: top,
        raised: step(0.42),
        selected: step(0.78),
        card: step(0.2),
        bar: step(0.12),
        track: tint.opacity(0.18),
        text,
        soft: mix(soft, text, 0.32),
        text_2: soft,
        text_3: mix(soft, top, 0.12),
        accent,
        accent_hi: mix(accent, white, 0.35),
        on_accent,
        liked: rgb(0x4d3a99),
        danger_text: rgb(0xff8c9b),
        selection: accent.opacity(0.3),
        well: low.opacity(0.55),
        line: tint.opacity(0.09),
        haze: tint.opacity(0.11),
        key: tint.opacity(0.16),
        shine: rgba(0xffffff30),
        liquid_top: raised.opacity(0.55),
        liquid_low: step(0.12).opacity(0.5),
        float_top: mix(raised, tint, 0.04).opacity(0.96),
        float_low: step(0.26).opacity(0.96),
        lilac_near: mix(near, tint, 0.45).opacity(0.3),
        lilac_far: tint.opacity(0.07),
        sky_top: top,
        sky_low: low,
        glow_near: near,
        glow_far: far,
        song_top: step(0.06),
        song_low: mix(low, top, 0.25),
        song_far: mix(far, tint, 0.4),
        star: mix(tint, white, 0.55),
    }
}

fn daylight() -> Palette {
    let (white, tint) = (rgb(WHITE), rgb(0x5a70c8));
    Palette {
        base: rgb(0xdde5f5),
        panel: rgb(0xeef2fb),
        raised: rgb(0xd9e2f6),
        selected: rgb(0xc6d3f1),
        card: rgb(0xfbfcff),
        bar: rgb(0xf6f8fe),
        track: tint.opacity(0.28),
        text: rgb(0x141b33),
        soft: rgb(0x3d486a),
        text_2: rgb(0x4c5776),
        text_3: rgb(0x5b6684),
        accent: rgb(0x3249c9),
        accent_hi: rgb(0x4a61df),
        on_accent: white,
        liked: rgb(0xb9a9f2),
        danger_text: rgb(0xb3243c),
        selection: rgba(0x3249c940),
        well: tint.opacity(0.16),
        line: tint.opacity(0.16),
        haze: tint.opacity(0.13),
        key: tint.opacity(0.2),
        shine: rgba(0xffffffd9),
        liquid_top: white.opacity(0.74),
        liquid_low: white.opacity(0.5),
        float_top: white.opacity(0.97),
        float_low: rgb(0xeff3fc).opacity(0.97),
        lilac_near: rgba(0x6c7dff40),
        lilac_far: tint.opacity(0.1),
        sky_top: rgb(0xeef2fb),
        sky_low: rgb(0xdde5f5),
        glow_near: white,
        glow_far: rgb(0xffdcbd),
        song_top: rgb(0xeef2fb),
        song_low: rgb(0xdde5f5),
        song_far: rgb(0xb9c2ff),
        star: rgb(0x7f93dd),
    }
}

pub fn palette(theme: Theme) -> Palette {
    match theme {
        Theme::Night => night(),
        Theme::Aurora => dark(&AURORA),
        Theme::Ember => dark(&EMBER),
        Theme::Rosewood => dark(&ROSEWOOD),
        Theme::DeepSea => dark(&DEEP_SEA),
        Theme::Moss => dark(&MOSS),
        Theme::Mono => dark(&MONO),
        Theme::Daylight => daylight(),
    }
}

thread_local! {
    static NOW: Cell<Palette> = Cell::new(night());
    static GOAL: Cell<Palette> = Cell::new(night());
    static FONT: RefCell<SharedString> = const { RefCell::new(SharedString::new_static(USUAL_FONT)) };
}

pub fn now() -> Palette {
    NOW.with(Cell::get)
}

pub fn goal() -> Palette {
    GOAL.with(Cell::get)
}

pub fn aim(goal: Palette) -> bool {
    GOAL.with(|g| g.replace(goal)) != goal
}

pub fn show(palette: Palette) {
    NOW.with(|n| n.set(palette));
}

pub fn is_light(palette: &Palette) -> bool {
    luminance(palette.base) > 0.4
}

pub fn font() -> SharedString {
    FONT.with(|f| f.borrow().clone())
}

pub fn set_font(name: SharedString) -> bool {
    FONT.with(|f| f.replace(name.clone())) != name
}

fn luminance(c: Rgba) -> f32 {
    let part = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b)
}

#[cfg(test)]
pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// White on a dark theme and black on a light one, for signs that allow nothing else.
pub fn pure() -> Rgba {
    if NOW.with(|n| is_light(&n.get())) { rgb(0x000000) } else { rgb(0xffffff) }
}

pub fn bright() -> Rgba {
    rgb(0xeef1fb)
}

pub fn danger() -> Rgba {
    rgb(0xc9485a)
}

pub fn liked_cover() -> gpui::Background {
    gpui::linear_gradient(135., gpui::linear_color_stop(rgb(0x4506f1), 0.), gpui::linear_color_stop(rgb(0xbde6dd), 1.))
}

/// Spotify's own DJ is blue there too.
pub fn dj() -> Rgba {
    rgb(0x2a62d8)
}

/// What a layout looks like: round corners, and glass or plain cards.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Skin {
    pub glass: bool,
    pub card: f32,
    pub panel: f32,
    pub row: f32,
    /// How big the header of a page is.
    pub title: f32,
}

thread_local! {
    static SKIN: Cell<Skin> = const { Cell::new(Skin { glass: false, card: 18., panel: 20., row: 10., title: 32. }) };
}

pub fn skin() -> Skin {
    SKIN.get()
}

pub fn wear(skin: Skin) {
    SKIN.set(skin);
}

thread_local! {
    static ROWS: Cell<f32> = const { Cell::new(0.) };
}

/// How close together the rows of lists are. True when it changed.
pub fn space(spacing: engine::look::Spacing) -> bool {
    use engine::look::Spacing;
    let more = match spacing {
        Spacing::Compact => -8.,
        Spacing::Normal => 0.,
        Spacing::Airy => 10.,
    };
    ROWS.replace(more) != more
}

/// The height of a row in a list that is usually this high.
pub fn row_h(usual: f32) -> f32 {
    let least: f32 = if super::room::phone() { 48. } else { 40. };
    (usual + ROWS.get()).max(least.min(usual))
}

/// A panel beside a page.
pub fn pane<E: Styled>(el: E, radius: f32) -> E {
    if skin().glass { liquid(el, radius) } else { el.rounded(px(radius)).bg(panel()).border_1().border_color(line()) }
}

/// The round corners of a cover. Spotify only allows small ones, and only two sizes.
pub fn corner(size: f32) -> f32 {
    if size <= 64. { 4. } else { 8. }
}

pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let part = |a: f32, b: f32| a + (b - a) * t.clamp(0., 1.);
    Rgba { r: part(a.r, b.r), g: part(a.g, b.g), b: part(a.b, b.b), a: part(a.a, b.a) }
}

/// The colour that `top` makes on `under`, without anything shining through.
pub fn over(top: Rgba, under: Rgba) -> Rgba {
    Rgba { a: 1., ..mix(under, Rgba { a: 1., ..top }, top.a) }
}

pub fn glow(colour: Rgba, strength: f32, blur: f32) -> BoxShadow {
    BoxShadow::new(px(0.), px(0.), colour.opacity(strength).into()).blur_radius(px(blur))
}

pub fn drop_shadow(strength: f32, down: f32, blur: f32) -> BoxShadow {
    let (ink, strength) = if is_light(&now()) { (0x2a3a6b, strength * 0.6) } else { (0x000000, strength) };
    BoxShadow::new(px(0.), px(down), rgb(ink).opacity(strength).into()).blur_radius(px(blur))
}

fn sheet<E: Styled>(el: E, radius: f32, top: Rgba, bottom: Rgba, edge: Rgba) -> E {
    let fill = gpui::linear_gradient(180., gpui::linear_color_stop(top, 0.), gpui::linear_color_stop(bottom, 1.));
    el.rounded(px(radius)).bg(fill).border_1().border_color(edge)
}

/// A card that lies on the page: glass, or plain where the layout is.
pub fn liquid<E: Styled>(el: E, radius: f32) -> E {
    if !skin().glass {
        return el.rounded(px(radius)).bg(mix(base(), card(), 0.86)).border_1().border_color(line());
    }
    sheet(el, radius, liquid_top(), liquid_low(), line()).shadow(vec![drop_shadow(0.18, 18., 44.), rim(0.17)])
}

pub fn floating<E: Styled>(el: E, radius: f32) -> E {
    // On a small screen a card always lies over text, which would shine through.
    if engine::mobile() {
        return docked(el, radius);
    }
    if !skin().glass {
        return el.rounded(px(radius)).bg(bar()).border_1().border_color(track()).shadow(vec![drop_shadow(0.34, 12., 36.)]);
    }
    sheet(el, radius, float_top(), float_low(), track()).shadow(vec![drop_shadow(0.42, 22., 56.), rim(0.24)])
}

/// Like `floating`, for bars that lists scroll under all the time.
pub fn docked<E: Styled>(el: E, radius: f32) -> E {
    if !skin().glass {
        return el.rounded(px(radius)).bg(over(bar(), base())).border_1().border_color(track()).shadow(vec![drop_shadow(0.34, 12., 36.)]);
    }
    sheet(el, radius, over(float_top(), base()), over(float_low(), base()), track()).shadow(vec![drop_shadow(0.42, 22., 56.), rim(0.24)])
}

pub fn lilac() -> gpui::Background {
    if !skin().glass {
        return mix(base(), card(), 0.86).into();
    }
    gpui::linear_gradient(150., gpui::linear_color_stop(lilac_near(), 0.), gpui::linear_color_stop(lilac_far(), 0.7))
}

/// The light along the upper edge, which only glass has.
pub fn rim(strength: f32) -> BoxShadow {
    let strength = if skin().glass { strength } else { 0. };
    BoxShadow::new(px(0.), px(1.), rgb(WHITE).opacity(strength).into()).inset()
}

#[cfg(target_os = "windows")]
pub const USUAL_FONT: &str = "Segoe UI";
#[cfg(target_os = "macos")]
pub const USUAL_FONT: &str = ".SystemUIFont";
#[cfg(target_os = "android")]
pub const USUAL_FONT: &str = "Roboto";

#[cfg(test)]
mod tests {
    use super::*;

    fn everything() -> Vec<(String, Palette)> {
        Theme::ALL.iter().map(|&t| (t.name().to_owned(), palette(t))).collect()
    }

    #[test]
    fn mixing_stays_between_the_two_colours() {
        assert_eq!(mix(base(), text(), 0.), base());
        assert_eq!(mix(base(), text(), 1.), text());
        assert_eq!(mix(base(), text(), 7.), text());
        let half = mix(rgb(0x000000), rgb(0xffffff), 0.5);
        assert!((half.r - 0.5).abs() < 0.01 && half.a == 1.);
    }

    #[test]
    fn words_can_be_read_in_every_theme() {
        let mut faint = Vec::new();
        for (name, p) in everything() {
            let grounds = [("base", p.base), ("panel", p.panel), ("card", p.card), ("bar", p.bar), ("float top", over(p.float_top, p.base)), ("float low", over(p.float_low, p.base)), ("glass", over(p.liquid_top, p.sky_top))];
            for (ground, under) in grounds {
                for (ink, colour, least) in [("text", p.text, 9.), ("soft", p.soft, 5.), ("text_2", p.text_2, 4.5), ("text_3", p.text_3, 3.9), ("accent", p.accent, 4.5), ("danger", p.danger_text, 4.)] {
                    let found = contrast(colour, under);
                    if found < least {
                        faint.push(format!("{name}: {ink} on {ground} is only {found:.2}"));
                    }
                }
            }
            for (what, a, b, least) in [("accent button", p.on_accent, p.accent, 6.), ("accent button, lit", p.on_accent, p.accent_hi, 4.5), ("white button", p.on_accent, p.text, 9.), ("chosen row", p.text, p.selected, 7.), ("soft on the glow", p.soft, p.glow_near, 4.5)] {
                let found = contrast(a, b);
                if found < least {
                    faint.push(format!("{name}: {what} is only {found:.2}"));
                }
            }
        }
        assert!(faint.is_empty(), "{}", faint.join("\n"));
    }

    #[test]
    fn only_daylight_is_light() {
        let light: Vec<_> = Theme::ALL.iter().filter(|&&t| is_light(&palette(t))).collect();
        assert_eq!(light, [&Theme::Daylight]);
    }

    #[test]
    fn changing_theme_goes_through_the_colours_between() {
        let (from, to) = (night(), daylight());
        assert!(aim(to) && !aim(to));
        assert_eq!((now(), goal()), (from, to));
        show(from.towards(to, 0.5));
        assert!(luminance(base()) > luminance(from.base) && luminance(base()) < luminance(to.base));
        assert_eq!(from.towards(to, 1.), to);
    }
}
