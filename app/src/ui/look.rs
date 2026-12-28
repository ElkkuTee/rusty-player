use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Bounds, Context, FontWeight, IntoElement, MouseButton, ParentElement, PathPromptOptions, Pixels, RenderImage, Rgba, SharedString, Styled, Task, div, img,
    prelude::*, relative,
};

use super::picture::{self, Source};
use super::player_bar::{follow_mouse, fraction, measure};
use super::settings::{chip, group, row};
use super::shell::Shell;
use super::sky::{Kind, Scene, thumbnail};
use super::theme::{self, Palette};
use super::zoom::px;
use super::{icon, label};
use super::touch::Hot as _;
use crate::look::{Backdrop, Look, Picture, TEXT_SIZES, Theme};
use crate::nav::Route;
use crate::store::{Prefs, ZOOMS};

const EASE: Duration = Duration::from_millis(420);
const FRAME: Duration = Duration::from_millis(16);
const TILE_W: f32 = 136.;
const TILE_H: f32 = 84.;
const TILE_R: f32 = 18.;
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
    previews_of: Option<(Palette, u64, String)>,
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
    let to = crate::look::picture_file().ok_or(NOT_A_PICTURE)?;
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

fn picked(tile: gpui::Stateful<gpui::Div>, on: bool) -> gpui::Stateful<gpui::Div> {
    tile.border_2().border_color(if on { theme::accent() } else { theme::accent().opacity(0.) })
}

const TILE_GAP: f32 = 12.;
/// The frame around a picked tile, on both sides.
const TILE_FRAME: f32 = 10.;

/// On a phone the tiles share the whole width, two of them at least.
fn tile_w() -> f32 {
    let room = super::room::now();
    if !room.phone {
        return TILE_W;
    }
    let (_, right, _, left) = room.covered;
    let wide = room.wide - left - right - 2. * (room.page_x + super::settings::card_x()) - 2.;
    let beside = ((wide + TILE_GAP) / (TILE_W + TILE_FRAME + TILE_GAP)).floor().max(2.);
    ((wide + TILE_GAP) / beside - TILE_GAP - TILE_FRAME).floor()
}

fn tile(id: (&'static str, usize), name: &'static str, on: bool, face: AnyElement) -> gpui::Stateful<gpui::Div> {
    let frame = picked(div().id((id.0, id.1 + 100)), on).p(px(3.)).rounded(px(TILE_R + 5.)).child(
        div().relative().w(px(tile_w())).h(px(TILE_H)).rounded(px(TILE_R)).overflow_hidden().shadow(vec![theme::rim(0.2)]).child(face),
    );
    div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .child(super::motion::lift(id, frame))
        .child(label(name, 13., FontWeight::SEMIBOLD, if on { theme::text() } else { theme::soft() }))
}

fn swatch(theme: Theme, cover: Option<Rgba>) -> AnyElement {
    let p = theme::palette(theme, cover);
    let sky = gpui::linear_gradient(200., gpui::linear_color_stop(p.glow_near, 0.), gpui::linear_color_stop(p.sky_low, 0.9));
    let line = |wide: f32, colour: Rgba| div().w(px(wide)).h(px(5.)).rounded(px(2.5)).bg(colour);
    let wide = (tile_w() - 50.).min(74.);
    let glass = div()
        .absolute()
        .left(px(10.))
        .bottom(px(10.))
        .w(px(wide))
        .h(px(34.))
        .px(px(9.))
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(5.))
        .rounded(px(11.))
        .bg(p.liquid_top)
        .shadow(vec![theme::rim(0.2)])
        .child(line(wide - 30., p.text))
        .child(line(wide - 44., p.text_2));
    let dot = div().absolute().right(px(12.)).bottom(px(14.)).size(px(24.)).rounded_full().bg(p.accent).shadow(vec![theme::glow(p.accent, 0.35, 12.)]);
    let note = (theme == Theme::Song).then(|| div().absolute().right(px(17.)).bottom(px(19.)).child(icon("disc", 14., p.on_accent)));
    div().size_full().rounded(px(TILE_R)).bg(sky).child(glass).child(dot).children(note).into_any_element()
}

impl Shell {
    pub(super) fn match_look(&mut self, cx: &mut Context<Self>) {
        let (look, zoom, playing) = {
            let m = self.model.read(cx);
            (m.prefs.look.clone(), m.prefs.zoom(), m.front().and_then(|i| i.cover("large")).map(str::to_owned))
        };
        let font = look.font.clone().map_or(SharedString::new_static(theme::USUAL_FONT), SharedString::from);
        let sizes = super::zoom::set(zoom, look.text());
        if theme::set_font(font) | sizes {
            self.list_scroll.remeasure();
            cx.refresh_windows();
        }
        let tint = if look.theme == Theme::Song { self.model.update(cx, |m, cx| m.tint(playing.as_deref(), cx)) } else { None };
        if look.theme == Theme::Song && playing.is_some() && tint.is_none() {
            return;
        }
        if theme::aim(theme::palette(look.theme, tint)) {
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
            let tint = self.model.update(cx, |m, cx| m.tint(playing.as_deref(), cx));
            return Some((Scene::song(ink, tint.unwrap_or(ink.selected)), 0.));
        }
        let (cover, strength) = match &route {
            Route::Liked => (None, 0.85),
            Route::Home => (playing.clone(), 0.3),
            page => (self.model.read(cx).pages.get(page).and_then(|p| p.header.image.clone()), 0.5),
        };
        let tint = if route == Route::Liked { Some(ink.liked) } else { self.model.update(cx, |m, cx| m.tint(cover.as_deref(), cx)) };
        let mut dim = 0.;
        let kind = match (look.backdrop, playing, &look.picture) {
            (Backdrop::Plain, ..) => Kind::Plain,
            (Backdrop::Aurora, ..) => Kind::Aurora,
            (Backdrop::Gradient, ..) => Kind::Gradient,
            (Backdrop::Cover, Some(url), _) => {
                let image = self.model.update(cx, |m, _| m.cover(Some(&url)))?;
                Kind::Picture(Source::cover(&url, image, ink.sky_low))
            }
            (Backdrop::Picture, _, Some(p)) => {
                dim = f32::from(look.dim) / 100.;
                Kind::Picture(Source::file(crate::look::picture_file()?, p.stamp, f32::from(look.blur)))
            }
            _ => Kind::Stars,
        };
        let scene = Scene::new(ink, kind, look.moving);
        Some((match tint {
            Some(tint) => scene.lit(tint, strength),
            None => scene,
        }, dim))
    }

    fn pick_look(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Look)) {
        self.edit_prefs(cx, |p| edit(&mut p.look));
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
            Ok(picture) => self.pick_look(cx, |l| {
                l.moving |= picture.moves;
                l.backdrop = Backdrop::Picture;
                l.picture = Some(picture);
            }),
            Err(why) => self.model.update(cx, |m, cx| m.show_notice(why.to_owned(), cx)),
        }
    }

    fn pick_backdrop(&mut self, backdrop: Backdrop, cx: &mut Context<Self>) {
        if backdrop == Backdrop::Picture && self.model.read(cx).prefs.look.picture.is_none() {
            self.choose_picture(cx);
        } else {
            self.pick_look(cx, |l| l.backdrop = backdrop);
        }
    }

    pub(super) fn slide_row(&mut self, id: &'static str, name: &'static str, at: f32, shown: String, slide: Slide, cx: &mut Context<Self>) -> AnyElement {
        let line = self.slides.lines.entry(id).or_default().clone();
        let (pressed, dragged) = (line.clone(), line.clone());
        let at = at.clamp(0., 1.);
        let track = div().w_full().h(px(4.)).rounded(px(2.)).bg(theme::track()).child(
            div().relative().h_full().w(relative(at)).rounded(px(2.)).bg(theme::accent()).child(
                div().absolute().right(px(-7.)).top(px(-5.)).size(px(14.)).rounded_full().bg(theme::text()).shadow(vec![theme::drop_shadow(0.3, 1., 4.)]),
            ),
        );
        let slider = div()
            .id(id)
            .relative()
            .w(px(LINE_W))
            .h(px(24.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(measure(&line))
            .child(follow_mouse(cx, move |this: &mut Self, to, released, cx| {
                if this.slides.held == Some(id) {
                    this.slides.held = (!released).then_some(id);
                    this.slide_pref(slide, fraction(dragged.get(), to), released, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.slides.held = Some(id);
                    this.slide_pref(slide, fraction(pressed.get(), e.position), false, cx);
                }),
            )
            .child(track);
        let shown = label(shown, 13., FontWeight::SEMIBOLD, theme::soft()).w(px(46.)).flex_none().text_right();
        row(name).child(div().flex().flex_none().items_center().gap(px(10.)).child(slider).child(shown)).into_any_element()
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
        let (url, picture, blur) = {
            let m = self.model.read(cx);
            let look = &m.prefs.look;
            (m.front().and_then(|i| i.cover("large")).map(str::to_owned), look.picture.clone(), f32::from(look.blur))
        };
        let cover = url.as_deref().and_then(|url| self.model.update(cx, |m, _| m.cover(Some(url)))).map(|image| (url.unwrap_or_default(), image));
        let of = (ink, picture.as_ref().map_or(0, |p| p.stamp), cover.as_ref().map(|(url, _)| url.clone()).unwrap_or_default());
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
                    Backdrop::Cover => cover.clone().map_or(Kind::Gradient, |(url, image)| Kind::Picture(Source::cover(&url, image, ink.sky_low))),
                    Backdrop::Picture => match (crate::look::picture_file(), &picture) {
                        (Some(path), Some(p)) => Kind::Picture(Source::file(path, p.stamp, blur * 0.15)),
                        _ => Kind::Plain,
                    },
                };
                (b, kind)
            })
            .collect();
        self.look_page.painting = Some(cx.spawn(async move |this, cx| {
            let (wide, high) = ((TILE_W * 2.) as u32, (TILE_H * 2.) as u32);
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

    fn themes(&mut self, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let cover = self.model.update(cx, |m, cx| {
            let url = m.front().and_then(|i| i.cover("large")).map(str::to_owned);
            m.tint(url.as_deref(), cx)
        });
        let tiles = Theme::ALL.iter().enumerate().map(|(i, &t)| {
            tile(("theme", i), t.name(), look.theme == t, swatch(t, cover)).on_click(cx.listener(move |this, _, _, cx| this.pick_look(cx, |l| l.theme = t)))
        });
        div().flex().flex_wrap().gap(px(TILE_GAP)).pt(px(6.)).pb(px(14.)).children(tiles).into_any_element()
    }

    fn backdrops(&mut self, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        self.paint_previews(cx);
        let previews = self.look_page.previews.clone();
        let tiles = Backdrop::ALL.iter().enumerate().map(|(i, &b)| {
            let empty = b == Backdrop::Picture && look.picture.is_none();
            let face = match previews.iter().find(|(of, _)| *of == b).filter(|_| !empty) {
                Some((_, sheet)) => img(sheet.clone()).size_full().aspect_ratio(tile_w() / TILE_H).object_fit(gpui::ObjectFit::Cover).rounded(px(TILE_R)).into_any_element(),
                None if empty => div().size_full().rounded(px(TILE_R)).bg(theme::key()).flex().items_center().justify_center().child(icon("plus", 22., theme::soft())).into_any_element(),
                None => div().size_full().rounded(px(TILE_R)).bg(theme::key()).into_any_element(),
            };
            tile(("backdrop", i), b.name(), look.backdrop == b, face).on_click(cx.listener(move |this, _, _, cx| this.pick_backdrop(b, cx)))
        });
        div().flex().flex_wrap().gap(px(TILE_GAP)).pt(px(6.)).pb(px(10.)).children(tiles).into_any_element()
    }

    fn picture_row(&mut self, name: String, cx: &mut Context<Self>) -> AnyElement {
        let change = super::setup::quiet_button("look-picture", "Change").self_center().on_click(cx.listener(|this, _, _, cx| this.choose_picture(cx)));
        row("Picture")
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap(px(14.))
                    .child(label(name, 13., FontWeight::MEDIUM, theme::text_2()).truncate())
                    .child(change),
            )
            .into_any_element()
    }

    fn fonts(&mut self, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let all = self.look_page.fonts.get_or_insert_with(|| Rc::new(readable(cx.text_system().all_font_names()))).clone();
        let chosen = look.font.clone().unwrap_or_else(|| theme::USUAL_FONT.to_owned());
        let mut few: Vec<SharedString> = GOOD_FONTS.iter().filter(|f| **f == theme::USUAL_FONT || all.iter().any(|a| a == *f)).map(|f| SharedString::new_static(f)).collect();
        if !few.iter().any(|f| *f == chosen) {
            few.push(chosen.clone().into());
        }
        let pick = |name: SharedString| cx.listener(move |this, _: &gpui::ClickEvent, _, cx| this.pick_look(cx, |l| l.font = (name != theme::USUAL_FONT).then(|| name.to_string())));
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
                                .on_click(cx.listener(move |this, _, _, cx| this.pick_look(cx, |l| l.font = (picked != theme::USUAL_FONT).then(|| picked.to_string()))))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .h(px(FONT_ROW * FONTS_SHOWN as f32));
            div().debug_selector(|| "all-fonts".into()).occlude().p(px(6.)).rounded(px(18.)).bg(theme::well()).child(list)
        });
        div().flex().flex_col().gap(px(12.)).pt(px(6.)).pb(px(8.)).child(div().flex().flex_wrap().gap(px(8.)).children(chips).child(more)).children(list).into_any_element()
    }

    pub(super) fn look_tab(&mut self, p: &Prefs, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let look = &p.look;
        let mut ground = vec![self.backdrops(look, cx)];
        if let (Backdrop::Picture, Some(kept)) = (look.backdrop, &look.picture) {
            ground.push(self.picture_row(kept.name.clone(), cx));
            ground.push(self.slide_row("look-dim", "Dim", f32::from(look.dim) / DIM_MOST, format!("{}%", look.dim), |p, to| p.look.dim = (to * DIM_MOST).round() as u8, cx));
            ground.push(self.slide_row("look-blur", "Blur", f32::from(look.blur) / BLUR_MOST, look.blur.to_string(), |p, to| p.look.blur = (to * BLUR_MOST).round() as u8, cx));
        }
        let can_move = match look.backdrop {
            Backdrop::Plain => false,
            Backdrop::Picture => look.picture.as_ref().is_some_and(|p| p.moves),
            _ => true,
        };
        if can_move {
            ground.push(self.switch_row("look-moving", "Animated background", look.moving, |p| p.look.moving = !p.look.moving, cx));
        }
        let size = |sizes: &[u16], now: u16| sizes.iter().map(|&s| (SharedString::from(format!("{s}%")), s == now, s)).collect::<Vec<_>>();
        let letters = size(&TEXT_SIZES, look.text());
        let zoom = size(&ZOOMS, p.zoom());
        let words = [
            self.fonts(look, cx),
            self.pick_row("look-text", "Text size", letters, |p, s| p.look.text_pct = s, cx),
            self.pick_row("set-zoom", "App size", zoom, |p, s| p.zoom_pct = s, cx),
        ];
        vec![group("Theme", [self.themes(look, cx)]), group("Background", ground), group("Text and size", words)]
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
