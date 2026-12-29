use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Bounds, Context, FontWeight, IntoElement, MouseButton, ParentElement, PathPromptOptions, Pixels, RenderImage, SharedString, Styled, Task, div, img,
    prelude::*, relative,
};

use super::picture::{self, Source};
use super::player_bar::{follow_mouse, fraction, measure};
use super::settings::{chip, part, row};
use super::shell::Shell;
use super::sky::{Kind, Scene, thumbnail};
use super::theme::{self, Palette};
use super::zoom::px;
use super::layouts::{self, Kind as LayoutKind};
use super::{icon, label};
use super::touch::Hot as _;
use engine::look::{Backdrop, Look, Picture, Theme};
use engine::nav::Route;
use engine::store::Prefs;

const EASE: Duration = Duration::from_millis(420);
const FRAME: Duration = Duration::from_millis(16);
/// How large the pictures of the backgrounds are painted.
const PAINTED: (u32, u32) = (320, 176);
const TILE_R: f32 = 12.;
const TILE_GAP: f32 = 12.;
const THEME_H: f32 = 56.;
const FONT_ROW: f32 = 36.;
const FONTS_SHOWN: usize = 6;
const BLUR_MOST: f32 = 32.;
const DIM_MOST: f32 = 90.;
const LINE_W: f32 = 200.;
const GOOD_FONTS: [&str; 5] = [theme::USUAL_FONT, "Bahnschrift", "Georgia", "Trebuchet MS", "Consolas"];
const PICTURES_ONLY: [&str; 9] = ["symbol", "wingdings", "webdings", "mdl2", "icons", "marlett", "emoji", "hololens", "mt extra"];
const TOO_BIG: &str = "This picture is larger than 60 MB. Pick a smaller one.";
const NOT_A_PICTURE: &str = "This file can't be used as a background. Pick a JPG, PNG, WebP, BMP or GIF.";

pub(super) type Slide = fn(&mut Prefs, f32);

#[derive(Default)]
pub(super) struct Slides {
    held: Option<&'static str>,
    lines: HashMap<&'static str, Rc<Cell<Bounds<Pixels>>>>,
}

#[derive(Default)]
pub(super) struct LookPage {
    fonts: Option<Rc<Vec<SharedString>>>,
    all_fonts: bool,
    previews: Vec<(Backdrop, Arc<RenderImage>)>,
    previews_of: Option<(Palette, u64)>,
    painting: Option<Task<()>>,
    easing: Option<Task<()>>,
}

#[cfg(test)]
impl LookPage {
    pub(super) fn open_fonts(&mut self, count: usize) {
        self.fonts = Some(Rc::new((0..count).map(|i| format!("Font {i}").into()).collect()));
        self.all_fonts = true;
    }
}

fn keep_picture(path: &Path) -> Result<Picture, &'static str> {
    let to = engine::look::picture_file().ok_or(NOT_A_PICTURE)?;
    let long = std::fs::metadata(path).map_err(|_| NOT_A_PICTURE)?.len();
    if long > picture::MOST_FILE {
        return Err(TOO_BIG);
    }
    let bytes = std::fs::read(path).ok().filter(|b| picture::can_open(b)).ok_or(NOT_A_PICTURE)?;
    let saved = to.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok()) && std::fs::write(&to, &bytes).is_ok();
    if !saved {
        return Err("Could not save the picture");
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Picture { name, stamp, moves: picture::moves(&bytes) })
}

fn readable(names: Vec<String>) -> Vec<SharedString> {
    let words = |name: &String| {
        let low = name.to_lowercase();
        !low.is_empty() && !low.starts_with(['@', '.']) && !PICTURES_ONLY.iter().any(|p| low.contains(p))
    };
    names.into_iter().filter(words).map(SharedString::from).collect()
}

/// Lays tiles beside each other so that they fill the whole width.
struct Grid {
    across: usize,
    wide: f32,
}

impl Grid {
    fn new(room: f32, least: f32) -> Self {
        Self::of(room, (((room + TILE_GAP) / (least + TILE_GAP)).floor() as usize).max(2))
    }

    fn of(room: f32, across: usize) -> Self {
        Self { across, wide: ((room - TILE_GAP * (across - 1) as f32) / across as f32).floor() }
    }

    fn show(&self, tiles: impl Iterator<Item = AnyElement>) -> gpui::Div {
        let tiles: Vec<_> = tiles.collect();
        debug_assert!(self.across > 0);
        div().flex().flex_wrap().gap(px(TILE_GAP)).children(tiles)
    }
}

/// One thing to pick, with its name below it. The frame shows which one is on.
fn tile(id: (&'static str, usize), name: &'static str, on: bool, wide: f32, high: f32, face: AnyElement) -> gpui::Stateful<gpui::Div> {
    let ring = if on { theme::accent() } else { theme::accent().opacity(0.) };
    let frame = div().w(px(wide)).h(px(high)).p(px(3.)).rounded(px(TILE_R + 5.)).border_2().border_color(ring).child(div().relative().size_full().rounded(px(TILE_R)).overflow_hidden().child(face));
    div()
        .id(id)
        .debug_selector(move || format!("{}-{}", id.0, id.1))
        .w(px(wide))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .child(super::motion::lift(id, div().id((id.0, id.1 + 100)).child(frame)))
        .child(label(name, 13., FontWeight::SEMIBOLD, if on { theme::text() } else { theme::soft() }).truncate())
}

fn swatch(theme: Theme) -> AnyElement {
    let p = theme::palette(theme);
    let sky = gpui::linear_gradient(140., gpui::linear_color_stop(p.glow_near, 0.), gpui::linear_color_stop(p.sky_low, 0.9));
    let dot = div().absolute().right(px(14.)).top(px(12.)).size(px(16.)).rounded_full().bg(p.accent);
    div().size_full().rounded(px(TILE_R)).bg(sky).child(dot).into_any_element()
}

#[derive(Clone, Copy)]
enum Ink {
    Panel,
    Page,
    Player,
}

/// A small picture of a layout: where its parts are, in percent of the window, and how round they are.
fn sketch(kind: LayoutKind) -> &'static [(f32, f32, f32, f32, Ink, f32)] {
    use Ink::*;
    match kind {
        LayoutKind::Calm => &[(0., 0., 6., 76., Panel, 3.), (8., 0., 92., 72., Page, 3.), (14., 82., 72., 18., Player, 6.)],
        LayoutKind::Library => &[(0., 0., 26., 78., Panel, 3.), (28., 0., 48., 78., Page, 3.), (78., 0., 22., 78., Panel, 3.), (0., 84., 100., 16., Player, 1.)],
        LayoutKind::Stage => &[(0., 0., 36., 100., Panel, 3.), (7., 12., 22., 50., Player, 3.), (39., 0., 61., 12., Panel, 3.), (39., 19., 61., 81., Page, 3.)],
        LayoutKind::Glass => &[
            (1., 3., 8., 94., Panel, 9.),
            (13., 6., 27., 26., Page, 7.),
            (43., 6., 27., 26., Page, 7.),
            (73., 6., 26., 26., Page, 7.),
            (13., 40., 86., 32., Page, 7.),
            (18., 80., 72., 18., Player, 9.),
        ],
        LayoutKind::Tiles => &[
            (0., 0., 34., 64., Panel, 3.),
            (36., 0., 34., 30., Page, 3.),
            (36., 34., 16., 30., Page, 3.),
            (54., 34., 16., 30., Page, 3.),
            (0., 68., 16., 32., Page, 3.),
            (18., 68., 16., 32., Page, 3.),
            (36., 68., 16., 32., Page, 3.),
            (54., 68., 16., 32., Page, 3.),
            (73., 0., 27., 54., Panel, 3.),
            (73., 58., 27., 42., Player, 3.),
        ],
    }
}

/// The same for a phone.
fn phone_sketch(kind: LayoutKind) -> &'static [(f32, f32, f32, f32, Ink, f32)] {
    use Ink::*;
    match kind {
        LayoutKind::Calm => &[
            (0., 0., 58., 6., Panel, 2.),
            (0., 11., 100., 17., Panel, 3.),
            (0., 32., 48., 8., Page, 2.),
            (52., 32., 48., 8., Page, 2.),
            (0., 45., 31., 20., Page, 3.),
            (34.5, 45., 31., 20., Page, 3.),
            (69., 45., 31., 20., Page, 3.),
            (0., 80., 100., 20., Player, 5.),
        ],
        LayoutKind::Library => &[
            (0., 0., 18., 78., Panel, 3.),
            (26., 0., 48., 6., Panel, 2.),
            (26., 11., 74., 17., Panel, 3.),
            (26., 34., 74., 9., Page, 2.),
            (26., 47., 74., 9., Page, 2.),
            (26., 60., 74., 9., Page, 2.),
            (0., 81., 100., 19., Player, 1.),
        ],
        LayoutKind::Stage => &[
            (4., 2., 42., 24., Player, 3.),
            (54., 6., 40., 5., Panel, 2.),
            (54., 15., 26., 4., Page, 2.),
            (0., 34., 100., 66., Page, 6.),
            (8., 42., 44., 6., Panel, 2.),
            (8., 54., 84., 9., Panel, 2.),
            (8., 67., 84., 9., Panel, 2.),
        ],
        LayoutKind::Glass => &[
            (0., 0., 58., 6., Panel, 2.),
            (0., 11., 100., 12., Panel, 7.),
            (0., 27., 100., 12., Panel, 7.),
            (0., 44., 48., 26., Page, 5.),
            (52., 44., 48., 26., Page, 5.),
            (0., 75., 100., 11., Player, 7.),
            (0., 89., 100., 11., Panel, 7.),
        ],
        LayoutKind::Tiles => &[
            (0., 0., 100., 34., Player, 4.),
            (0., 38., 48., 19., Panel, 4.),
            (52., 38., 48., 19., Page, 4.),
            (0., 61., 48., 19., Page, 4.),
            (52., 61., 48., 19., Panel, 4.),
            (0., 87., 22., 13., Page, 3.),
            (26., 87., 22., 13., Page, 3.),
            (52., 87., 22., 13., Page, 3.),
            (78., 87., 22., 13., Page, 3.),
        ],
    }
}

fn layout_face(kind: LayoutKind) -> AnyElement {
    let sketch = if super::room::phone() { phone_sketch } else { sketch };
    let parts = sketch(kind).iter().map(|&(x, y, w, h, ink, round)| {
        let colour = match ink {
            Ink::Panel => theme::track(),
            Ink::Page => theme::haze(),
            Ink::Player => theme::accent(),
        };
        div().absolute().left(relative(x / 100.)).top(relative(y / 100.)).w(relative(w / 100.)).h(relative(h / 100.)).rounded(px(round)).bg(colour)
    });
    div().size_full().p(px(8.)).bg(theme::well()).child(div().relative().size_full().children(parts)).into_any_element()
}

impl Shell {
    pub(super) fn match_look(&mut self, cx: &mut Context<Self>) {
        let (look, zoom) = {
            let p = &self.model.read(cx).prefs;
            (p.look.clone(), p.zoom())
        };
        let font = look.font.clone().map_or(SharedString::new_static(theme::USUAL_FONT), SharedString::from);
        let sizes = super::zoom::set(zoom, look.text());
        if theme::set_font(font) | sizes | theme::space(look.spacing) {
            self.list_scroll.remeasure();
            cx.refresh_windows();
        }
        self.match_calm(cx);
        if theme::aim(theme::palette(look.theme)) {
            self.ease_colours(cx);
        }
    }

    pub(super) fn settle_look(&mut self) {
        self.look_page.easing = None;
        theme::show(theme::goal());
    }

    fn ease_colours(&mut self, cx: &mut Context<Self>) {
        let (from, goal) = (theme::now(), theme::goal());
        if cfg!(test) || cx.reduce_motion() {
            theme::show(goal);
            return cx.refresh_windows();
        }
        let start = Instant::now();
        self.look_page.easing = Some(cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                let t = (start.elapsed().as_secs_f32() / EASE.as_secs_f32()).min(1.);
                cx.update(|cx| {
                    theme::show(from.towards(goal, t * t * (3. - 2. * t)));
                    cx.refresh_windows();
                });
                if t >= 1. {
                    break;
                }
            }
        }));
    }

    pub(super) fn scene(&mut self, cx: &mut Context<Self>) -> Option<(Scene, f32)> {
        let ink = theme::goal();
        let (route, look, playing) = {
            let m = self.model.read(cx);
            (m.history.current().clone(), m.prefs.look.clone(), m.front().and_then(|i| i.cover("large")).map(str::to_owned))
        };
        if route == Route::Lyrics {
            let tint = if look.cover_tint { self.model.update(cx, |m, cx| m.tint(playing.as_deref(), cx)) } else { None };
            return Some((Scene::song(ink, tint.unwrap_or(ink.selected)), 0.));
        }
        let (cover, strength) = match &route {
            Route::Liked => (None, 0.85),
            Route::Home => (playing, 0.3),
            page => (self.model.read(cx).pages.get(page).and_then(|p| p.header.image.clone()), 0.5),
        };
        let tint = if route == Route::Liked { Some(ink.liked) } else if !look.cover_tint { None } else { self.model.update(cx, |m, cx| m.tint(cover.as_deref(), cx)) };
        let mut dim = 0.;
        let kind = match (look.backdrop, &look.picture) {
            (Backdrop::Plain, _) => Kind::Plain,
            (Backdrop::Aurora, _) => Kind::Aurora,
            (Backdrop::Gradient, _) => Kind::Gradient,
            (Backdrop::Picture, Some(p)) => {
                dim = f32::from(look.dim) / 100.;
                Kind::Picture(Source::file(engine::look::picture_file()?, p.stamp, f32::from(look.blur)))
            }
            _ => Kind::Stars,
        };
        let scene = Scene::new(ink, kind, look.moving && !self.calm);
        Some((match tint {
            Some(tint) => scene.lit(tint, strength),
            None => scene,
        }, dim))
    }

    pub(super) fn change_look(&mut self, edit: impl FnOnce(&mut Look), cx: &mut Context<Self>) {
        self.edit_prefs(cx, |p| edit(&mut p.look));
    }

    pub(super) fn pick_layout(&mut self, kind: LayoutKind, cx: &mut Context<Self>) {
        self.change_look(|l| l.layout = kind, cx);
        if !super::room::phone() && super::room::now().wide < layouts::of(kind).least() {
            self.model.update(cx, |m, cx| m.show_notice(format!("Make the window wider to see {}", kind.name()), cx));
        }
    }

    /// Less movement: because someone asked for it, or to save the battery.
    pub(super) fn match_calm(&mut self, cx: &mut Context<Self>) {
        let p = &self.model.read(cx).prefs;
        let calm = p.look.still || if engine::mobile() { p.save_battery } else { !p.full_power && self.on_battery };
        if std::mem::replace(&mut self.calm, calm) != calm {
            cx.defer(move |cx| cx.set_reduce_motion(calm));
            cx.notify();
        }
    }

    fn choose_picture(&mut self, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Use as background".into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let kept = cx.background_executor().spawn(async move { keep_picture(&path) }).await;
            this.update(cx, |this, cx| this.picture_kept(kept, cx)).ok();
        })
        .detach();
    }

    pub(super) fn picture_kept(&mut self, kept: Result<Picture, &'static str>, cx: &mut Context<Self>) {
        match kept {
            Ok(picture) => self.change_look(|l| {
                l.moving |= picture.moves;
                l.backdrop = Backdrop::Picture;
                l.picture = Some(picture);
            }, cx),
            Err(why) => self.model.update(cx, |m, cx| m.show_notice(why.to_owned(), cx)),
        }
    }

    fn pick_backdrop(&mut self, backdrop: Backdrop, cx: &mut Context<Self>) {
        if backdrop == Backdrop::Picture && self.model.read(cx).prefs.look.picture.is_none() {
            self.choose_picture(cx);
        } else {
            self.change_look(|l| l.backdrop = backdrop, cx);
        }
    }

    /// A line to drag along. `act` gets the new place, and whether the person let go.
    pub(super) fn slider(&mut self, id: &'static str, wide: Option<f32>, at: f32, act: impl Fn(&mut Self, f32, bool, &mut Context<Self>) + Copy + 'static, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let line = self.slides.lines.entry(id).or_default().clone();
        let (pressed, dragged) = (line.clone(), line.clone());
        let at = at.clamp(0., 1.);
        let track = div().w_full().h(px(4.)).rounded(px(2.)).bg(theme::track()).child(
            div().relative().h_full().w(relative(at)).rounded(px(2.)).bg(theme::accent()).child(
                div().absolute().right(px(-7.)).top(px(-5.)).size(px(14.)).rounded_full().bg(theme::text()).shadow(vec![theme::drop_shadow(0.3, 1., 4.)]),
            ),
        );
        div()
            .id(id)
            .debug_selector(move || id.into())
            .relative()
            .map(|d| match wide {
                Some(wide) => d.w(px(wide)),
                None => d.w_full(),
            })
            .h(px(24.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(measure(&line))
            .child(follow_mouse(cx, move |this: &mut Self, to, released, cx| {
                if this.slides.held == Some(id) {
                    this.slides.held = (!released).then_some(id);
                    act(this, fraction(dragged.get(), to), released, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.slides.held = Some(id);
                    act(this, fraction(pressed.get(), e.position), false, cx);
                }),
            )
            .child(track)
    }

    fn slide_control(&mut self, id: &'static str, at: f32, shown: String, slide: Slide, cx: &mut Context<Self>) -> AnyElement {
        let slider = self.slider(id, Some(LINE_W), at, move |this, to, released, cx| this.slide_pref(slide, to, released, cx), cx);
        let shown = label(shown, 13., FontWeight::SEMIBOLD, theme::soft()).w(px(46.)).flex_none().text_right();
        div().flex().flex_none().items_center().gap(px(10.)).child(slider).child(shown).into_any_element()
    }

    fn slide_pref(&mut self, slide: Slide, to: f32, settled: bool, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            slide(&mut m.prefs, to);
            if settled {
                m.prefs.save();
            }
            cx.notify();
        });
        cx.notify();
    }

    fn paint_previews(&mut self, cx: &mut Context<Self>) {
        let ink = theme::goal();
        let (picture, blur) = {
            let look = &self.model.read(cx).prefs.look;
            (look.picture.clone(), f32::from(look.blur))
        };
        let of = (ink, picture.as_ref().map_or(0, |p| p.stamp));
        if self.look_page.previews_of.as_ref() == Some(&of) {
            return;
        }
        self.look_page.previews_of = Some(of);
        let kinds: Vec<(Backdrop, Kind)> = Backdrop::ALL
            .iter()
            .map(|&b| {
                let kind = match b {
                    Backdrop::Stars => Kind::Stars,
                    Backdrop::Aurora => Kind::Aurora,
                    Backdrop::Gradient => Kind::Gradient,
                    Backdrop::Plain => Kind::Plain,
                    Backdrop::Picture => match (engine::look::picture_file(), &picture) {
                        (Some(path), Some(p)) => Kind::Picture(Source::file(path, p.stamp, blur * 0.15)),
                        _ => Kind::Plain,
                    },
                };
                (b, kind)
            })
            .collect();
        self.look_page.painting = Some(cx.spawn(async move |this, cx| {
            let (wide, high) = PAINTED;
            let painted = cx.background_executor().spawn(async move { kinds.into_iter().map(|(b, kind)| (b, thumbnail(&Scene::new(ink, kind, false), wide, high))).collect::<Vec<_>>() }).await;
            this.update(cx, |this, cx| {
                for (_, old) in std::mem::replace(&mut this.look_page.previews, painted) {
                    cx.drop_image(old, None);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn close_look_page(&mut self, cx: &mut Context<Self>) {
        self.look_page.previews_of = None;
        self.look_page.painting = None;
        self.look_page.all_fonts = false;
        for (_, old) in std::mem::take(&mut self.look_page.previews) {
            cx.drop_image(old, None);
        }
    }

    /// The layouts and the themes, above the rows of the Look page.
    pub(super) fn look_parts(&mut self, p: &Prefs, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let look = &p.look;
        let room = self.settings_w();
        // Never four, which would leave the fifth alone in its row.
        let grid = Grid::of(room, if super::room::phone() || room >= 460. { 3 } else { 2 });
        let tall = if super::room::phone() { (grid.wide * 1.35).min(190.) } else { 116. };
        let shapes = LayoutKind::ALL.iter().enumerate().map(|(i, &k)| {
            tile(("layout", i), k.name(), look.layout == k, grid.wide, tall, layout_face(k)).on_click(cx.listener(move |this, _, _, cx| this.pick_layout(k, cx))).into_any_element()
        });
        let shapes = part("Layout", grid.show(shapes));
        let grid = Grid::new(room, if super::room::phone() { 140. } else { 130. });
        let colours = Theme::ALL.iter().enumerate().map(|(i, &t)| {
            tile(("theme", i), t.name(), look.theme == t, grid.wide, THEME_H + 10., swatch(t)).on_click(cx.listener(move |this, _, _, cx| this.change_look(|l| l.theme = t, cx))).into_any_element()
        });
        vec![shapes, part("Theme", grid.show(colours))]
    }

    pub(super) fn backdrop_row(&mut self, p: &Prefs, cx: &mut Context<Self>) -> AnyElement {
        self.paint_previews(cx);
        let look = &p.look;
        let grid = Grid::new(self.settings_w() - 2. * super::settings::card_x() - 2., 110.);
        let previews = self.look_page.previews.clone();
        let tiles = Backdrop::ALL.iter().enumerate().map(|(i, &b)| {
            let empty = b == Backdrop::Picture && look.picture.is_none();
            let face = match previews.iter().find(|(of, _)| *of == b).filter(|_| !empty) {
                Some((_, sheet)) => img(sheet.clone()).size_full().object_fit(gpui::ObjectFit::Cover).rounded(px(TILE_R)).into_any_element(),
                None => div().size_full().bg(theme::key()).flex().items_center().justify_center().children(empty.then(|| icon("plus", 22., theme::soft()))).into_any_element(),
            };
            tile(("backdrop", i), b.name(), look.backdrop == b, grid.wide, 84., face).on_click(cx.listener(move |this, _, _, cx| this.pick_backdrop(b, cx))).into_any_element()
        });
        div().pb(px(14.)).child(row("Background", "")).child(grid.show(tiles)).into_any_element()
    }

    pub(super) fn picture_row(&mut self, p: &Prefs, cx: &mut Context<Self>) -> AnyElement {
        let change = super::setup::quiet_button("look-picture", "Change").self_center().on_click(cx.listener(|this, _, _, cx| this.choose_picture(cx)));
        row("Your picture", p.look.picture.as_ref().map(|kept| kept.name.clone()).unwrap_or_default()).child(change).into_any_element()
    }

    pub(super) fn dim_control(&mut self, p: &Prefs, cx: &mut Context<Self>) -> AnyElement {
        let dim = p.look.dim;
        self.slide_control("look-dim", f32::from(dim) / DIM_MOST, format!("{dim}%"), |p, to| p.look.dim = (to * DIM_MOST).round() as u8, cx)
    }

    pub(super) fn blur_control(&mut self, p: &Prefs, cx: &mut Context<Self>) -> AnyElement {
        let blur = p.look.blur;
        self.slide_control("look-blur", f32::from(blur) / BLUR_MOST, blur.to_string(), |p, to| p.look.blur = (to * BLUR_MOST).round() as u8, cx)
    }

    pub(super) fn font_row(&mut self, p: &Prefs, cx: &mut Context<Self>) -> AnyElement {
        let look = &p.look;
        let all = self.look_page.fonts.get_or_insert_with(|| Rc::new(readable(cx.text_system().all_font_names()))).clone();
        let chosen = look.font.clone().unwrap_or_else(|| theme::USUAL_FONT.to_owned());
        let mut few: Vec<SharedString> = GOOD_FONTS.iter().filter(|f| **f == theme::USUAL_FONT || all.iter().any(|a| a == *f)).map(|f| SharedString::new_static(f)).collect();
        if !few.iter().any(|f| *f == chosen) {
            few.push(chosen.clone().into());
        }
        let pick = |name: SharedString| cx.listener(move |this, _: &gpui::ClickEvent, _, cx| this.change_look(|l| l.font = (name != theme::USUAL_FONT).then(|| name.to_string()), cx));
        let chips: Vec<_> = few.into_iter().enumerate().map(|(i, name)| chip(("font", i), name.clone(), *name == *chosen).font_family(name.clone()).on_click(pick(name))).collect();
        let open = self.look_page.all_fonts;
        let more = chip("font-more", if open { "Fewer fonts" } else { "More fonts" }.into(), false).debug_selector(|| "font-more".into()).on_click(cx.listener(|this, _, _, cx| {
            this.look_page.all_fonts = !this.look_page.all_fonts;
            cx.notify();
        }));
        let list = open.then(|| {
            let list = gpui::uniform_list(
                "all-fonts",
                all.len(),
                cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|i| {
                            let name = all[i].clone();
                            let on = *name == *chosen;
                            let picked = name.clone();
                            div()
                                .id(("any-font", i))
                                .debug_selector(move || format!("font-{i}"))
                                .h(px(FONT_ROW))
                                .w_full()
                                .px(px(14.))
                                .flex()
                                .items_center()
                                .rounded(px(12.))
                                .cursor_pointer()
                                .when(on, |d| d.bg(theme::key()))
                                .hot(theme::haze())
                                .font_family(name.clone())
                                .child(label(name, 15., FontWeight::NORMAL, if on { theme::accent() } else { theme::text() }).truncate())
                                .on_click(cx.listener(move |this, _, _, cx| this.change_look(|l| l.font = (picked != theme::USUAL_FONT).then(|| picked.to_string()), cx)))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .h(px(FONT_ROW * FONTS_SHOWN as f32));
            div().debug_selector(|| "all-fonts".into()).occlude().p(px(6.)).rounded(px(18.)).bg(theme::well()).child(list)
        });
        div().flex().flex_col().gap(px(12.)).pb(px(14.)).child(row("Font", "").mb(px(-12.))).child(div().flex().flex_wrap().gap(px(8.)).children(chips).child(more)).children(list).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fonts_with_letters_are_offered() {
        let names = ["Arial", "@Yu Gothic", "Wingdings 2", "Segoe MDL2 Assets", "Segoe UI Emoji", "Georgia", ""].map(str::to_owned).to_vec();
        assert_eq!(readable(names), ["Arial", "Georgia"]);
    }

    #[test]
    fn a_file_that_is_no_picture_is_refused() {
        let path = std::env::temp_dir().join(format!("rusty-player-no-picture-{}", std::process::id()));
        std::fs::write(&path, b"hello").unwrap();
        assert_eq!(keep_picture(&path), Err(NOT_A_PICTURE));
        assert_eq!(keep_picture(Path::new("nowhere.png")), Err(NOT_A_PICTURE));
    }
}
