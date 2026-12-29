use std::collections::HashSet;
use std::rc::Rc;

use gpui::{
    AnimationExt, AnyElement, Context, Focusable, FontWeight, IntoElement, MouseButton, ParentElement, SharedString, Styled,
    Window, div, prelude::*, relative,
};

use super::menu::Target;
use super::room::{floor, page_x, top as room_top};
use super::shell::Shell;
use super::tracks::{Sort, SortKey, view};
use super::{art, icon, label, theme};
use super::zoom::{px, unpx};
use engine::nav::Route;
use engine::state::fmt_time;
use engine::web_api::library::{Card, Header, Home, Library, Me, Track};

/// A row of a song list, with the spacing that was picked.
fn row_h() -> f32 {
    theme::row_h(56.)
}


#[derive(Clone, Copy)]
pub(super) enum RowKind {
    Numbered(usize),
    Plain,
}

impl RowKind {
    fn number(self) -> Option<usize> {
        match self {
            RowKind::Numbered(n) => Some(n),
            RowKind::Plain => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Description {
    uri: String,
    text: String,
    height: gpui::Pixels,
    ready: bool,
}

impl Description {
    fn show(&mut self, uri: &str, text: &str) -> gpui::Pixels {
        if self.uri != uri {
            *self = Self { uri: uri.to_owned(), ready: text.is_empty(), ..Self::default() };
        }
        if text.is_empty() {
            return gpui::Pixels::ZERO;
        }
        self.text = text.to_owned();
        self.height
    }

    fn measured(&mut self, height: gpui::Pixels) -> bool {
        let rounding = gpui::px(2.);
        if self.text.is_empty() || self.ready && (height - self.height).abs() < rounding {
            return false;
        }
        self.height = height;
        self.ready = true;
        true
    }
}

const CARD_MIN: f32 = 150.;
const CARD_GAP: f32 = 20.;
const COVER_W: f32 = 152.;
const HEADER_H: f32 = 176.;
/// The row with the way back, above the cover on a phone.
const BACK_H: f32 = 44.;
/// Below this height a phone shows a smaller cover, so that some songs are in sight.
const SHORT: f32 = 470.;
const FOLDED_H: f32 = 56.;
const HOME_H: f32 = 176.;
const HOME_LOW: f32 = 76.;
const FIND_W: f32 = 190.;
const TOP_BUTTON: f32 = 44.;
pub(super) const NARROW: f32 = 640.;
const ALBUM_W: f32 = 0.26;

pub fn recent_cards(home: &Home, lib: Option<&Library>, max: usize) -> Vec<Card> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for r in &home.recent {
        let from_lib = |uri: &str| {
            lib.and_then(|l| l.playlists.iter().chain(&l.albums).chain(&l.artists).find(|c| c.uri == uri).cloned())
        };
        let card = match r.context.as_deref() {
            Some(c) if c.starts_with("spotify:playlist:") || c.starts_with("spotify:artist:") => from_lib(c),
            _ => r.track.album.as_ref().map(|a| {
                from_lib(&a.uri).unwrap_or_else(|| Card {
                    uri: a.uri.clone(),
                    name: a.name.clone(),
                    subtitle: r.track.artist_line(),
                    image: r.track.art.clone(),
                    thumb: r.track.cover.clone(),
                    ..Default::default()
                })
            }),
        };
        if let Some(card) = card
            && seen.insert(card.uri.clone())
        {
            out.push(card);
            if out.len() == max {
                break;
            }
        }
    }
    out
}

pub fn total_length(ms: u64) -> String {
    let secs = ms / 1000;
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("about {h} hr {m} min") } else { format!("{m} min {s} sec") }
}

fn title_size(title: &str, room: f32) -> f32 {
    let long = title.chars().count().max(1) as f32 * TITLE_LETTER;
    let (one_line, two_lines) = (room / long, room * 1.7 / long);
    one_line.max(two_lines.min(TITLE_TWO_LINES)).clamp(22., 54.)
}

pub(super) fn page() -> gpui::Div {
    div().relative().flex().flex_col().gap(px(16.)).px(px(page_x())).pt(px(room_top())).pb(px(floor() + 20.))
}

fn card_width(room: f32) -> f32 {
    let across = ((room + CARD_GAP) / (CARD_MIN + CARD_GAP)).floor().max(if super::room::phone() { 2. } else { 3. });
    ((room - CARD_GAP * (across - 1.)) / across).floor()
}

pub(super) fn greeting(hour: Option<u16>) -> &'static str {
    match hour {
        Some(5..12) => "Good morning",
        Some(12..18) => "Good afternoon",
        Some(_) => "Good evening",
        None => "Welcome back",
    }
}

#[cfg(target_os = "windows")]
pub(super) fn hour() -> Option<u16> {
    let mut now = Default::default();
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now) };
    Some(now.wHour)
}

#[cfg(target_os = "macos")]
pub(super) fn hour() -> Option<u16> {
    None
}

#[cfg(target_os = "android")]
pub(super) fn hour() -> Option<u16> {
    let mut now = unsafe { std::mem::zeroed::<libc::tm>() };
    let at = unsafe { libc::time(std::ptr::null_mut()) };
    (!unsafe { libc::localtime_r(&at, &mut now) }.is_null()).then_some(now.tm_hour as u16)
}

/// The one main button of a page.
pub(super) fn main_pill(id: &'static str, name: &'static str, text: &'static str) -> gpui::Stateful<gpui::Div> {
    div().id(id).flex_none().cursor_pointer().child(super::motion::over((id, 0usize), div(), move |t| {
        div()
            .h(px(44.))
            .px(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(9.))
            .rounded(px(22.))
            .bg(theme::mix(theme::accent(), theme::accent_hi(), t))
            .shadow(vec![theme::glow(theme::accent(), 0.2 + 0.12 * t, 26.)])
            .child(icon(name, 15., theme::on_accent()))
            .child(label(text, 15., FontWeight::BOLD, theme::on_accent()))
            .into_any_element()
    }))
}

/// A button beside the main one.
pub(super) fn soft_pill(id: &'static str, text: impl Into<SharedString>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .h(px(44.))
        .px(px(22.))
        .flex_none()
        .flex()
        .items_center()
        .rounded(px(22.))
        .bg(theme::key())
        .shadow(vec![theme::rim(0.18)])
        .cursor_pointer()
        .child(super::motion::halo(id, theme::haze(), 22.))
        .child(label(text, 15., FontWeight::SEMIBOLD, theme::text()))
}

pub(super) fn round_button(id: &'static str, name: &'static str, ink: gpui::Rgba) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .size(px(44.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme::key())
        .shadow(vec![theme::rim(0.18)])
        .cursor_pointer()
        .child(super::motion::halo(id, theme::haze(), 22.))
        .child(icon(name, 18., ink))
}

fn day(iso: &str) -> Option<String> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut parts = iso.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?.parse::<usize>().ok()?, parts.next()?.parse::<u8>().ok()?);
    Some(format!("{} {day}, {year}", MONTHS.get(month.checked_sub(1)?)?))
}

fn profile_header(me: &Me, playlists: usize, lib: Option<&Library>) -> Header {
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    Header {
        uri: format!("spotify:user:{}", me.id),
        kind: "Profile".into(),
        title: me.name.clone(),
        meta: lib.map_or_else(String::new, |l| {
            format!("{} · {}", count(playlists, "playlist"), count(l.artists.len(), "followed artist"))
        }),
        image: me.art.clone().or_else(|| me.image.clone()),
        round: true,
        ..Default::default()
    }
}

fn phone_cover() -> f32 {
    let room = super::room::now();
    if room.tall - super::hand::now().frame.above - room.floor < SHORT { 72. } else { 112. }
}

fn header_h() -> f32 {
    if super::room::phone() { BACK_H + 8. + phone_cover() + 14. + 44. } else { HEADER_H }
}

pub(super) fn back_button(id: &'static str) -> gpui::Stateful<gpui::Div> {
    use super::touch::Hot as _;
    div().id(id).debug_selector(move || id.into()).size(px(BACK_H)).flex_none().flex().items_center().justify_center().rounded_full().cursor_pointer().hot(theme::haze()).child(icon("back", 22., theme::text()))
}

/// One of the two buttons below a cover on a phone. Both are equally wide.
fn half_pill(id: &'static str, sign: &'static str, text: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
    let ink = if on { theme::accent() } else { theme::text() };
    div()
        .id(id)
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(44.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(9.))
        .rounded(px(22.))
        .bg(theme::key())
        .cursor_pointer()
        .child(super::motion::halo(id, theme::haze(), 22.))
        .child(icon(sign, 16., ink))
        .child(label(text, 15., FontWeight::SEMIBOLD, ink))
}

const TITLE_LETTER: f32 = 0.56;
const TITLE_TWO_LINES: f32 = 28.;
pub(super) const DATES_ROOM: f32 = 700.;
const DATE_W: f32 = 110.;

fn is_liked_songs(h: &Header) -> bool {
    h.title == "Liked Songs" && h.image.is_none()
}

pub(super) fn section(title: &str) -> gpui::Div {
    div().pt(px(14.)).child(label(SharedString::from(title.to_owned()), 20., FontWeight::BOLD, theme::text()))
}

impl Shell {
    pub(super) fn main_content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (AnyElement, bool) {
        let route = self.model.read(cx).history.current().clone();
        match route {
            Route::Home => self.home_page(window, cx),
            Route::Drift => (self.drift_page(cx), false),
            Route::Library => (self.library_panel(window, cx), false),
            Route::NextUp => (self.next.clone().into_any_element(), false),
            Route::Search(q) => (self.search_page(&q, window, cx), true),
            Route::Settings => (self.settings_page(window, cx), true),
            Route::Profile => (self.profile_page(cx), true),
            Route::Lyrics => (self.lyrics_page(false, window, cx), false),
            Route::Files(p) if p == engine::files::ALL && let Some(page) = self.files_page(window, cx) => (page, true),
            Route::Artist(_) => (self.artist_page(&route, cx), true),
            r => (self.track_page(&r, window, cx), false),
        }
    }

    pub(super) fn card_grid(&mut self, prefix: &'static str, cards: Vec<Card>, room: f32, cx: &mut Context<Self>) -> AnyElement {
        let wide = card_width(room);
        let covers: Vec<_> = self.model.update(cx, |m, _| cards.iter().map(|c| m.cover(c.image.as_deref())).collect());
        let body = |c: &Card, cover: AnyElement| {
            let words = |d: gpui::Div| if c.round { d.items_center() } else { d };
            div()
                .relative()
                .w(px(wide))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(cover)
                .child(
                    words(div().w_full().flex().flex_col())
                        .gap(px(2.))
                        .line_height(relative(1.25))
                        .child(label(c.name.clone(), 14., FontWeight::SEMIBOLD, theme::text()).max_w_full().truncate())
                        .child(label(c.subtitle.clone(), 13., FontWeight::NORMAL, theme::text_2()).max_w_full().truncate()),
                )
        };
        let origin = Rc::new(std::cell::Cell::new(gpui::Point::<gpui::Pixels>::default()));
        let mut ghosts = vec![{
            let origin = origin.clone();
            gpui::canvas(move |b, _, _| origin.set(b.origin), |_, _, _, _| {}).absolute().top_0().left_0().size_full().into_any_element()
        }];
        let mut cells = Vec::new();
        for (i, (c, cover)) in cards.into_iter().zip(covers).enumerate() {
            let key: SharedString = format!("{prefix}|{}", c.uri).into();
            let radius = if c.round { wide / 2. } else { theme::corner(wide) };
            let (at, origin) = (self.grid_at.clone(), origin.clone());
            let record = key.clone();
            ghosts.push(
                body(&c, art(cover.clone(), px(wide), c.round))
                    .child(
                        gpui::canvas(
                            move |b, window, _| {
                                let o = origin.get();
                                let p = (unpx(b.origin.x - o.x), unpx(b.origin.y - o.y));
                                if at.borrow_mut().insert(record, p) != Some(p) {
                                    window.refresh();
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    .into_any_element(),
            );
            let Some((x, y)) = self.grid_at.borrow().get(&key).copied() else { continue };
            let route = Route::from_uri(&c.uri);
            let uri = c.uri.clone();
            let menu_card = c.clone();
            let hero = self.hero(c.uri.clone(), super::hero::Rank::Card, cover, wide, c.round);
            let hero = div().rounded(px(radius)).shadow(vec![theme::drop_shadow(0.24, 12., 26.)]).child(hero).into_any_element();
            let card = body(&c, hero)
                .id((prefix, i))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| match route.clone() {
                    Some(r) => this.go(r, cx),
                    None => this.play(Some(uri.clone()), Vec::new(), String::new(), cx),
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| this.open_menu(e.position, Target::Card(menu_card.clone()), cx)),
                );
            let card = div()
                .relative()
                .child(super::motion::lift((prefix, i), card))
                .with_spring((key.clone(), 0usize), gpui::SpringAnimation::new(super::library::PANEL_SPRING).to(px(y)), |el, y| el.top(y));
            cells.push(
                div()
                    .absolute()
                    .top_0()
                    .child(card)
                    .with_spring((key, 1usize), gpui::SpringAnimation::new(super::library::PANEL_SPRING).to(px(x)), |el, x| el.left(x))
                    .into_any_element(),
            );
        }
        div()
            .relative()
            .child(div().relative().flex().flex_wrap().gap(px(CARD_GAP)).opacity(0.).children(ghosts))
            .children(cells)
            .into_any_element()
    }

    pub(super) fn track_row(
        &mut self,
        id: (&'static str, usize),
        kind: RowKind,
        t: &Track,
        context: Option<String>,
        uris: Rc<Vec<String>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let playing = self.model.read(cx).marked() == Some(t.uri.as_str());
        let row = kind.number().map(|n| n - 1);
        let picked = row.is_some_and(|i| self.is_picked(i, &t.uri));
        let cover = self.model.update(cx, |m, _| m.cover(t.cover.as_deref()));
        let phone = super::room::phone();
        // In blocks every song has its own.
        let apart = phone && super::layouts::kind() == super::layouts::Kind::Tiles;
        let (tall, picture) = if kind.number().is_some() { (row_h(), if phone && !apart { 46. } else { 40. }) } else { (theme::row_h(64.), 48.) };
        let title_color = if playing { theme::accent() } else { theme::text() };
        let track = t.clone();
        let menu_track = t.clone();
        let row = div()
            .id(id)
            .w_full()
            .min_h(px(if apart { tall - 6. } else { tall }))
            .py(px(if phone { 4. } else { 8. }))
            .px(px(if phone && !apart && !theme::skin().glass { 4. } else { 12. }))
            .when(apart, |d| d.bg(theme::over(theme::panel(), theme::base())))
            .flex()
            .items_center()
            .gap(px(12.))
            .relative()
            .rounded(px(16.))
            .cursor_pointer()
            .when(playing, |d| d.bg(theme::accent().opacity(0.09)))
            .when(picked, |d| d.bg(theme::accent().opacity(0.2)))
            .child(super::motion::halo(id, theme::haze(), 16.))
            .children(kind.number().filter(|_| !phone || picked).map(|n| {
                div()
                    .w(px(24.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .text_size(super::zoom::letters(14.))
                    .text_color(if playing { theme::accent() } else { theme::text_2() })
                    .map(|d| if picked { d.child(icon("check", 16., theme::accent())) } else { d.child(n.to_string()) })
            }))
            .child(art(cover, px(picture), false))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .line_height(relative(1.25))
                    .child(label(t.name.clone(), 15., FontWeight::SEMIBOLD, title_color).truncate())
                    .child(label(t.artist_line(), 13., FontWeight::NORMAL, theme::text_2()).truncate()),
            )
            .when(kind.number().is_some() && self.main_w >= NARROW, |d| {
                d.child(
                    div()
                        .w(relative(ALBUM_W))
                        .min_w_0()
                        .line_height(relative(1.25))
                        .child(label(t.album.as_ref().map(|a| a.name.clone()).unwrap_or_default(), 13., FontWeight::NORMAL, theme::text_2()).truncate()),
                )
            })
            .when(self.dates && kind.number().is_some(), |d| {
                d.child(div().w(px(DATE_W)).flex_none().child(label(day(&t.added).unwrap_or_default(), 13., FontWeight::NORMAL, theme::text_2())))
            })
            .child(
                div()
                    .w(px(52.))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .text_size(super::zoom::letters(13.))
                    .text_color(theme::text_2())
                    .child(fmt_time(t.duration_ms as f64)),
            )
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                if !row.is_some_and(|i| this.pick_click(i, e.modifiers(), cx)) {
                    this.play(context.clone(), uris.as_ref().clone(), track.uri.clone(), cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    let several = if picked { this.picked(cx) } else { Vec::new() };
                    let target = if several.len() > 1 { Target::Tracks(several) } else { Target::Track(menu_track.clone()) };
                    this.open_menu(e.position, target, cx)
                }),
            );
        if apart { div().w_full().py(px(3.)).child(row).into_any_element() } else { row.into_any_element() }
    }

    fn page_tint(&mut self, h: &Header, cx: &mut Context<Self>) -> gpui::Rgba {
        if is_liked_songs(h) {
            return theme::liked();
        }
        self.model.update(cx, |m, cx| m.tint(h.image.as_deref(), cx)).unwrap_or(theme::selected())
    }

    fn header(&mut self, h: &Header, length: Option<String>, actions: Option<AnyElement>, extras: Vec<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let phone = super::room::phone();
        let meta = [h.meta.clone()].into_iter().chain(length.filter(|_| !phone)).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
        let picture = self.model.update(cx, |m, _| m.cover(h.image.as_deref()));
        let wide = if phone { phone_cover() } else { COVER_W };
        let size = px(wide);
        let radius = if h.round { wide / 2. } else { theme::corner(wide) };
        let cover = if is_liked_songs(h) {
            div().size(size).flex_none().rounded(px(radius)).bg(theme::liked_cover()).flex().items_center().justify_center().child(icon("heart-fill", 64., theme::bright())).into_any_element()
        } else if h.uri == engine::files::ALL {
            super::files::tile(wide)
        } else if h.image.is_none() && h.kind == "Profile" {
            let initial: String = h.title.chars().take(1).flat_map(char::to_uppercase).collect();
            div()
                .size(size)
                .flex_none()
                .rounded_full()
                .bg(theme::raised())
                .flex()
                .items_center()
                .justify_center()
                .child(label(initial, 68., FontWeight::BOLD, theme::accent()))
                .into_any_element()
        } else {
            self.hero(h.uri.clone(), super::hero::Rank::Header, picture, wide, h.round)
        };
        let tint = self.page_tint(h, cx);
        let cover = div().flex_none().rounded(px(radius)).shadow(vec![theme::glow(tint, 0.4, 34.), theme::drop_shadow(0.34, 14., 26.)]).child(cover);
        let title = label(h.title.clone(), title_size(&h.title, self.main_w - wide - if phone { 48. } else { 76. }), FontWeight::EXTRA_BOLD, theme::text()).line_height(relative(1.08));
        let edit = self.model.read(cx).is_mine(h.owner_id.as_deref()).then(|| h.clone());
        let words = div().id("page-title").flex().flex_col().gap(px(4.)).min_w_0().child(title).child(self.description(h)).children((!meta.is_empty()).then(|| label(meta, 15., FontWeight::NORMAL, theme::soft())));
        let words = words.when_some(edit, |d, h| {
            d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| this.edit_playlist(h.uri.clone(), h.title.clone(), h.description.clone(), window, cx)))
        });
        if phone {
            let back = back_button("page-back").ml(px(-10.)).on_click(cx.listener(|this, _, _, cx| {
                if this.model.read(cx).history.can_back() { this.step(false, cx) } else { this.go(Route::Library, cx) }
            }));
            return div()
                .h(px(header_h()))
                .flex()
                .flex_col()
                .justify_between()
                .child(div().h(px(BACK_H)).flex_none().flex().items_center().gap(px(10.)).child(back).child(div().flex_1()).children(extras))
                .child(div().flex().items_center().gap(px(16.)).child(cover).child(div().flex_1().min_w_0().child(words)))
                .children(actions)
                .into_any_element();
        }
        div()
            .h(px(HEADER_H))
            .flex()
            .items_center()
            .gap(px(26.))
            .child(cover)
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(16.)).child(words).children(actions))
            .into_any_element()
    }

    /// What the two big buttons of a page do on a phone.
    fn halves(&self, context: String, first: String, shuffle: bool, cx: &mut Context<Self>) -> AnyElement {
        let (here, playing, mixes) = {
            let m = self.model.read(cx);
            (m.plays_list(&context), m.heard().0, m.shuffle().mixes())
        };
        let mix = context.clone();
        let play = if here && playing { half_pill("page-play", "pause", "Pause", false) } else { half_pill("page-play", "play", "Play", false) };
        let play = play.on_click(cx.listener(move |this, _, _, cx| {
            this.model.update(cx, |m, cx| {
                if here { m.toggle_play() } else { m.play_list(context.clone(), first.clone()) }
                m.tell_if_waiting(cx);
                cx.notify();
            })
        }));
        let shuffle = shuffle.then(|| {
            half_pill("page-shuffle", "shuffle", "Shuffle", mixes).on_click(cx.listener(move |this, _, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.play_shuffled(mix.clone());
                    m.tell_if_waiting(cx);
                    cx.notify();
                })
            }))
        });
        div().debug_selector(|| "actions".into()).w_full().flex().gap(px(10.)).child(play).children(shuffle).into_any_element()
    }

    fn description(&self, h: &Header) -> AnyElement {
        let mut shown = self.description.borrow_mut();
        let target = shown.show(&h.uri, &h.description);
        let full = shown.height;
        let state = self.description.clone();
        let line = div()
            .flex_none()
            .overflow_hidden()
            .mt(px(-8.))
            .child(div().pt(px(8.)).child(label(shown.text.clone(), 14., FontWeight::NORMAL, theme::text_2()).line_clamp(1)))
            .on_children_prepainted(move |children, window, _| {
                if state.borrow_mut().measured(children[0].size.height) {
                    window.request_animation_frame();
                }
            });
        if !shown.ready {
            return line.into_any_element();
        }
        line.with_spring(
            SharedString::from(format!("description|{}", h.uri)),
            gpui::SpringAnimation::new(super::library::PANEL_SPRING).to(target),
            move |el, now| el.h(now.max(gpui::Pixels::ZERO)).opacity(if full > gpui::Pixels::ZERO { (now / full).clamp(0., 1.) } else { 0. }),
        )
        .into_any_element()
    }

    fn play_button(&self, id: &'static str, context: String, first: String, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        main_pill(id, "play", "Play").on_click(cx.listener(move |this, _, _, cx| {
            this.model.update(cx, |m, cx| {
                m.play_list(context.clone(), first.clone());
                m.tell_if_waiting(cx);
            })
        }))
    }

    fn save_button(&self, uri: String, artist: bool, cx: &mut Context<Self>) -> AnyElement {
        let saved = self.model.read(cx).is_saved(&uri);
        let toggle = cx.listener(move |this, _, _, cx| {
            this.model.update(cx, |m, cx| {
                m.toggle_saved(uri.clone());
                cx.notify();
            })
        });
        if !artist {
            let ink = if saved { theme::accent() } else { theme::text() };
            return round_button("save", if saved { "heart-fill" } else { "heart" }, ink).on_click(toggle).into_any_element();
        }
        div()
            .id("follow")
            .relative()
            .h(px(44.))
            .flex_none()
            .px(px(20.))
            .flex()
            .items_center()
            .rounded(px(22.))
            .bg(theme::key())
            .shadow(vec![theme::rim(0.18)])
            .cursor_pointer()
            .child(super::motion::halo("follow", theme::haze(), 22.))
            .child(label(if saved { "Following" } else { "Follow" }, 15., FontWeight::SEMIBOLD, if saved { theme::accent() } else { theme::text() }))
            .on_click(toggle)
            .into_any_element()
    }

    fn sort_head(&self, id: &'static str, text: &'static str, key: SortKey, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let on = self.sort.key == key && key != SortKey::Default;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .text_size(super::zoom::letters(13.))
            .text_color(if on { theme::text() } else { theme::text_2() })
            .hover(|s| s.text_color(theme::text()))
            .child(text)
            .children(on.then(|| icon(if self.sort.reverse { "chevron-down" } else { "chevron-up" }, 14., theme::text())))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sort = if key == SortKey::Default { Sort::default() } else { this.sort.click(key) };
                cx.notify();
            }))
    }

    fn track_page(&mut self, route: &Route, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let page = self.model.read(cx).pages.get(route).cloned();
        let Some(page) = page else {
            let err = self.model.read(cx).page_errors.get(route).cloned();
            return self::page().child(label(err.unwrap_or_default(), 14., FontWeight::NORMAL, theme::text_2())).into_any_element();
        };
        let filter_text = self.filter.read(cx).text().to_owned();
        let mine = self.model.read(cx).is_mine(page.header.owner_id.as_deref());
        let twins = if page.complete && (mine || *route == Route::Liked) { self.find_doubles(&page) } else { Rc::default() };
        self.picks.doubles &= !twins.is_empty();
        self.view = Rc::new(if self.picks.doubles { twins.iter().flatten().copied().collect() } else { view(&page.tracks, self.sort, &filter_text) });
        let uris = Rc::new(Vec::<String>::new());
        let context = Some(page.header.uri.clone());
        let playing_uri = self.model.read(cx).playback.uri().map(str::to_owned);
        let playing_at = playing_uri.and_then(|u| self.view.iter().position(|&i| page.tracks[i].uri == u));
        let first = page.tracks.first().map(|t| t.uri.clone()).unwrap_or_default();
        let filter_focus = self.filter.read(cx).focus_handle(cx);
        let focused = filter_focus.is_focused(window);

        let length = page.complete.then(|| total_length(page.tracks.iter().map(|t| t.duration_ms).sum()));
        let top = self.list_scroll.logical_scroll_top();
        if self.bar_held.get().is_none() {
            let long = self.view.len() as f32 * row_h() > unpx(window.viewport_size().height);
            self.folded = long && (top.item_ix > 0 || unpx(top.offset_in_item) > 8.);
        }
        let folded = self.folded;
        let save = (!matches!(route, Route::Liked | Route::Files(_)) && !mine).then(|| self.save_button(page.header.uri.clone(), false, cx));
        let shuffle_on = self.model.read(cx).shuffle().mixes();
        let context_uri = page.header.uri.clone();
        let shuffle = round_button("page-shuffle", "shuffle", if shuffle_on { theme::accent() } else { theme::text() }).on_click(cx.listener(move |this, _, _, cx| {
            this.model.update(cx, |m, cx| {
                m.play_shuffled(context_uri.clone());
                m.tell_if_waiting(cx);
                cx.notify();
            })
        }));
        let narrow = self.main_w < NARROW;
        let all_files = page.header.uri == engine::files::ALL;
        let extras: usize = twins.iter().map(|g| g.len() - 1).sum();
        let find_twins = (extras > 0).then(|| {
            let tip = if self.picks.doubles { "Show all songs".to_owned() } else { format!("Show {extras} duplicate{}", if extras == 1 { "" } else { "s" }) };
            round_button("doubles", "doubles", if self.picks.doubles { theme::accent() } else { theme::text() })
                .debug_selector(|| "doubles".into())
                .tooltip(super::tip(tip))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_doubles(&twins, cx)))
        });
        let phone = super::room::phone();
        let locate = playing_at.filter(|_| !narrow).map(|at| {
            round_button("locate", "locate", theme::text()).tooltip(super::tip("Go to the song that is playing")).on_click(cx.listener(move |this, _, _, cx| {
                let rows = (unpx(this.list_scroll.viewport_bounds().size.height) / row_h()) as usize;
                this.list_scroll.scroll_to(gpui::ListOffset { item_ix: at.saturating_sub(rows / 2), offset_in_item: px(0.) });
                cx.notify();
            }))
        });
        let finding = focused || !filter_text.is_empty();
        // The folded bar of a phone has no room for the name, the field and all the buttons at once.
        let tight = phone && folded && finding;
        let find = div()
            .id("find")
            .debug_selector(|| "find".into())
            .w(px(if !narrow { FIND_W } else if finding { 130. } else { 44. }))
            .when(tight, |d| d.flex_1())
            .h(px(44.))
            .px(px(if narrow { 12. } else { 16. }))
            .min_w(px(44.))
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(22.))
            .bg(theme::key())
            .shadow(vec![theme::rim(0.18)])
            .cursor_text()
            .border_1()
            .border_color(if focused { theme::accent().opacity(0.45) } else { theme::accent().opacity(0.) })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&filter_focus, cx))
            .child(icon("search", 18., theme::text()))
            .child(div().flex_1().min_w_0().child(self.filter.clone()));
        if phone {
            let halves = (!folded).then(|| self.halves(page.header.uri.clone(), first.clone(), true, cx));
            let mut extras: Vec<AnyElement> = if all_files { self.files_actions(true, cx) } else { Vec::new() };
            extras.extend(save);
            extras.extend(find_twins.map(IntoElement::into_any_element));
            extras.push(find.into_any_element());
            let bar = folded.then(|| {
                let title = label(page.header.title.clone(), 20., FontWeight::BOLD, theme::text()).flex_1().min_w_0().truncate();
                let play = {
                    let (here, playing) = { let m = self.model.read(cx); (m.plays_list(&page.header.uri), m.heard().0) };
                    let (uri, first) = (page.header.uri.clone(), first.clone());
                    round_button("page-play", if here && playing { "pause" } else { "play" }, theme::text()).on_click(cx.listener(move |this, _, _, cx| {
                        this.model.update(cx, |m, cx| {
                            if here { m.toggle_play() } else { m.play_list(uri.clone(), first.clone()) }
                            m.tell_if_waiting(cx);
                            cx.notify();
                        })
                    }))
                };
                let back = back_button("page-back").ml(px(-10.)).on_click(cx.listener(|this, _, _, cx| {
                    if this.model.read(cx).history.can_back() { this.step(false, cx) } else { this.go(Route::Library, cx) }
                }));
                let find = extras.pop();
                super::menu::reveal(div().h(px(FOLDED_H)).flex().items_center().gap(px(10.)).child(back).children((!tight).then_some(title)).children((!tight).then_some(play)).children(find), "page-fold-title", 8.).into_any_element()
            });
            let header = self.header(&page.header, length, halves, extras, cx);
            return self.song_page(route, header, bar, None, all_files, context, uris, window, cx);
        }
        let actions = div()
            .debug_selector(|| "actions".into())
            .flex()
            .when(folded && !tight, |d| d.flex_none())
            .when(tight, |d| d.flex_1())
            .when(!folded || tight, |d| d.min_w_0())
            .items_center()
            .gap(px(10.))
            .child(self.play_button("page-play", page.header.uri.clone(), first, cx))
            .child(shuffle)
            .children((all_files && !tight).then(|| self.files_actions(narrow, cx)).into_iter().flatten())
            .children(save.filter(|_| !tight))
            .children(locate)
            .children(find_twins.filter(|_| !tight))
            .when(!phone || !folded || finding, |d| d.child(find))
            .into_any_element();
        let (in_header, in_bar) = if folded { (None, Some(actions)) } else { (Some(actions), None) };
        let header = self.header(&page.header, length, in_header, Vec::new(), cx);
        let fold_cover = if all_files {
            super::files::tile(44.)
        } else if is_liked_songs(&page.header) {
            super::library::liked_tile(44.)
        } else {
            let cover = self.model.update(cx, |m, _| m.cover(page.header.image.as_deref()));
            art(cover, px(44.), page.header.round)
        };
        let bar = in_bar.map(|actions| {
            let title = label(page.header.title.clone(), 22., FontWeight::BOLD, theme::text()).flex_1().min_w_0().truncate();
            super::menu::reveal(div().h(px(FOLDED_H)).flex().items_center().gap(px(14.)).child(fold_cover).children((!tight).then_some(title)).child(actions), "page-fold-title", 8.).into_any_element()
        });

        let columns = div()
            .h(px(32.))
            .px(px(12.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .child(div().w(px(24.)).flex_none().flex().justify_center().child(self.sort_head("col-n", "#", SortKey::Default, cx)))
            .child(div().w(px(40.)).flex_none())
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(self.sort_head("col-title", "Title", SortKey::Title, cx))
                    .child(div().text_size(super::zoom::letters(13.)).text_color(theme::text_2()).child("·"))
                    .child(self.sort_head("col-artist", "Artist", SortKey::Artist, cx)),
            )
            .when(!narrow, |d| d.child(div().w(relative(ALBUM_W)).child(self.sort_head("col-album", "Album", SortKey::Album, cx))))
            .when(self.dates, |d| d.child(div().w(px(DATE_W)).flex_none().child(self.sort_head("col-added", "Added", SortKey::Added, cx))))
            .child(div().w(px(52.)).flex_none().flex().justify_end().child(self.sort_head("col-time", "Time", SortKey::Duration, cx)));

        self.song_page(route, header, bar, Some(columns.into_any_element()), all_files, context, uris, window, cx)
    }

    /// The header, what is left of it while someone reads on, and the songs.
    #[allow(clippy::too_many_arguments)]
    fn song_page(
        &mut self,
        route: &Route,
        header: AnyElement,
        bar: Option<AnyElement>,
        columns: Option<AnyElement>,
        all_files: bool,
        context: Option<String>,
        uris: Rc<Vec<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (phone, folded, full_h) = (super::room::phone(), self.folded, header_h());
        self.sync_list(route, window, cx);
        let list = gpui::list(
            self.list_scroll.clone(),
            cx.processor(move |this: &mut Shell, ix: usize, _window, cx| {
                if let Some((i, t)) = this.list_gone.at(ix).map(|l| l.item.clone()) {
                    let row = this.track_row(("row-gone", ix), RowKind::Numbered(i + 1), &t, context.clone(), uris.clone(), cx);
                    return this.list_gone.at(ix).map_or(div(), |l| l.fold(row, px(0.))).into_any_element();
                }
                let ix = this.list_gone.row(ix);
                let route = this.model.read(cx).history.current().clone();
                let track = {
                    let m = this.model.read(cx);
                    m.pages.get(&route).and_then(|p| this.view.get(ix).and_then(|&i| p.tracks.get(i).map(|t| (i, t.clone()))))
                };
                match track {
                    Some((i, t)) => this.track_row(("row", i), RowKind::Numbered(i + 1), &t, context.clone(), uris.clone(), cx),
                    None => div().into_any_element(),
                }
            }),
        )
        .w_full()
        .flex_1()
        .min_h_0()
        .pb(px(floor()));

        let pills = all_files.then(|| div().flex_none().pb(px(8.)).child(self.files_pills(window, cx)));
        let folding = gpui::SpringAnimation::new(super::library::PANEL_SPRING).to(px(if folded { FOLDED_H + 4. } else { full_h + 20. }));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px(px(page_x()))
            .pt(px(room_top()))
            .child(div().relative().flex_none().with_spring("page-fold", folding, move |el, h| {
                let open = ((unpx(h) - FOLDED_H - 4.) / (full_h + 16. - FOLDED_H)).clamp(0., 1.);
                let window = div().absolute().left(px(-page_x())).right(px(-page_x())).top(px(-20.)).bottom(px(-16. * open)).px(px(page_x())).pt(px(20.)).overflow_hidden();
                el.h(h.max(px(0.))).child(window.opacity(open * open).child(header)).children(bar.map(|bar| div().absolute().top_0().left_0().right_0().child(bar)))
            }))
            .children(pills)
            .children(columns)
            .child(
                div().debug_selector(|| "songs".into()).relative().flex_1().min_h_0().flex().flex_col().when(phone && theme::skin().glass, |d| theme::liquid(d, 22.).overflow_hidden()).child(list).child(
                    super::scroll::bar(self.list_scroll.clone(), self.bar_held.clone()).right(px(-18.)).top_0().bottom(px(floor())),
                )
                .child(self.to_top(cx)),
            )
            .into_any_element()
    }

    fn to_top(&self, cx: &mut Context<Self>) -> AnyElement {
        let climbing = self.climb.going();
        // On a narrow page the bar for selected songs takes its place.
        let shown = super::scroll::far_down(&self.list_scroll) && (self.main_w >= NARROW || self.picks.rows.is_empty());
        let button = theme::docked(div(), TOP_BUTTON / 2.)
            .id("to-top")
            .debug_selector(|| "to-top".into())
            .size(px(TOP_BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .cursor_pointer()
            .child(super::motion::halo("to-top", theme::haze(), TOP_BUTTON / 2.))
            // While the list is on its way, the same button stops it.
            .children((!climbing).then(super::touch::steady).flatten())
            .child(icon("chevron-up", 20., theme::text()))
            .tooltip(super::tip("Back to top"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.wheel.stop();
                this.climb.start(this.list_scroll.clone(), cx.entity_id(), window, cx);
                cx.notify();
            }));
        let ease = gpui::SpringAnimation::new(super::library::PANEL_SPRING).to(px(if shown { 100. } else { 0. }));
        div()
            .absolute()
            .right_0()
            .bottom(px(floor()))
            .with_spring("to-top-in", ease, move |el, at| {
                let t = (unpx(at) / 100.).clamp(0., 1.);
                if t < 0.02 { el } else { el.opacity(t).mb(px(8. * (t - 1.))).child(button) }
            })
            .into_any_element()
    }

    fn sync_list(&mut self, route: &Route, window: &mut Window, cx: &mut Context<Self>) {
        for (from, at, track) in self.model.update(cx, |m, _| std::mem::take(&mut m.gone)) {
            let Some(row) = self.list_view.iter().position(|&i| i == at).filter(|_| from == *route) else { continue };
            let rest = self.list_view.iter().filter(|&&i| i != at).map(|&i| i - usize::from(i > at)).collect();
            self.list_view = Rc::new(rest);
            let slot = self.list_gone.slot(row);
            let height = self.list_scroll.bounds_for_item(slot).map_or(px(row_h()), |b| b.size.height);
            self.list_gone.add(slot, (at, track), height);
        }
        for at in self.list_gone.take_done() {
            self.list_scroll.splice(at..at + 1, 0);
        }
        if *self.view != *self.list_view {
            let (old, new) = (self.list_view.len(), self.view.len());
            if old > 0 && self.view.starts_with(&self.list_view) {
                let end = old + self.list_gone.len();
                self.list_scroll.splice(end..end, new - old);
                let _ = self.list_scroll.clone().with_uniform_item_height(px(row_h()));
            } else if self.list_view.starts_with(&self.view) && self.list_gone.len() == 0 {
                self.list_scroll.splice(new..old, 0);
            } else {
                self.list_gone.clear();
                self.list_scroll.reset_with_uniform_height(new, px(row_h()));
            }
            self.list_view = self.view.clone();
        }
        for l in self.list_gone.iter() {
            self.list_scroll.remeasure_items(l.at..l.at + 1);
            window.request_animation_frame();
        }
    }

    fn artist_page(&mut self, route: &Route, cx: &mut Context<Self>) -> AnyElement {
        let Some(page) = self.model.read(cx).pages.get(route).cloned() else {
            let err = self.model.read(cx).page_errors.get(route).cloned().unwrap_or_default();
            return self::page().child(label(err, 14., FontWeight::NORMAL, theme::text_2())).into_any_element();
        };
        let follow = self.save_button(page.header.uri.clone(), true, cx);
        let actions = if super::room::phone() {
            self.halves(page.header.uri.clone(), String::new(), false, cx)
        } else {
            let play = self.play_button("artist-play", page.header.uri.clone(), String::new(), cx);
            div().flex().items_center().gap(px(10.)).child(play).into_any_element()
        };
        let actions = div().flex().items_center().gap(px(10.)).child(div().when(super::room::phone(), |d| d.flex_1()).child(actions)).child(follow).into_any_element();
        let mut body = self::page().child(self.header(&page.header, None, Some(actions), Vec::new(), cx));
        let room = self.main_w - 2. * page_x();
        for (i, (title, cards)) in page.shelves.into_iter().enumerate() {
            let prefix = ["shelf-a", "shelf-b", "shelf-c", "shelf-d"].get(i).copied().unwrap_or("shelf-e");
            body = body.child(section(&title)).child(self.card_grid(prefix, cards, room, cx));
        }
        body.into_any_element()
    }

    fn profile_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (me, profile, error, lib, playlists) = {
            let m = self.model.read(cx);
            (m.me.clone(), m.profile.clone(), m.profile_error.clone(), m.library.clone(), m.my_playlists())
        };
        let room = self.main_w - 2. * page_x();
        let mut body = page();
        if let Some(me) = &me {
            body = body.child(self.header(&profile_header(me, playlists.len(), lib.as_ref()), None, None, Vec::new(), cx));
        }
        if let (None, Some(e)) = (&profile, error) {
            body = body.child(label(SharedString::from(e), 15., FontWeight::NORMAL, theme::text_2()));
        }
        if let Some(p) = profile {
            if !p.artists.is_empty() {
                body = body.child(section("Top artists this month")).child(self.card_grid("top-artists", p.artists, room, cx));
            }
            if !p.tracks.is_empty() {
                let rows: Vec<_> = p
                    .tracks
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        self.track_row(("prof-top", i), RowKind::Numbered(i + 1), t, None, Rc::new(vec![t.uri.clone()]), cx)
                    })
                    .collect();
                body = body.child(section("Top songs this month")).child(div().flex().flex_col().children(rows));
            }
        }
        if !playlists.is_empty() {
            body = body.child(section("Playlists")).child(self.card_grid("profile-pl", playlists, room, cx));
        }
        if let Some(l) = lib
            && !l.artists.is_empty()
        {
            body = body.child(section("Following")).child(self.card_grid("following", l.artists, room, cx));
        }
        body.into_any_element()
    }

    fn home_cards(&mut self, home: Option<&Home>, cx: &mut Context<Self>) -> AnyElement {
        let (front, playing, liked) = {
            let m = self.model.read(cx);
            (m.front().cloned(), m.heard().0, m.pages.get(&Route::Liked).map(|p| p.header.meta.clone()).filter(|t| !t.is_empty()))
        };
        let phone = super::room::phone();
        let last = home.and_then(|h| h.recent.first()).map(|r| r.track.clone());
        let shown = phone && front.is_some();
        let song = front
            // On a phone the small player already shows it.
            .filter(|_| !phone)
            .map(|i| (i.name().to_owned(), i.artists(), i.cover("large").map(str::to_owned), None))
            .or_else(|| last.filter(|_| !shown).map(|t| (t.name.clone(), t.artist_line(), t.art.clone().or(t.cover.clone()), Some(t.uri.clone()))));
        let card = |id: &'static str, grow: f32, basis: f32| {
            div().id(id).debug_selector(|| id.into()).relative().flex_grow(grow).flex_basis(px(basis)).min_w_0().h(px(if phone && id != "home-song" { HOME_LOW } else { HOME_H })).flex().rounded(px(theme::skin().card)).shadow(vec![theme::rim(0.2), theme::drop_shadow(0.16, 14., 30.)])
        };
        let resume = song.map(|(name, by, picture, uri)| {
            let cover = self.model.update(cx, |m, _| m.cover(picture.as_deref()));
            let (title, text) = if playing { ("Playing now", "Pause") } else { ("Pick up where you left off", "Resume") };
            let button = main_pill("home-resume", if playing { "pause" } else { "play" }, text).on_click(cx.listener(move |this, _, _, cx| match uri.clone() {
                Some(uri) => this.play(None, vec![uri.clone()], uri, cx),
                None => this.model.update(cx, |m, cx| {
                    m.toggle_play();
                    cx.notify();
                }),
            }));
            card("home-song", 5., 380.).p(px(16.)).items_center().gap(px(22.)).bg(theme::lilac()).child(art(cover, px(HOME_H - 32.), false)).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(label(title, 13., FontWeight::SEMIBOLD, theme::soft()))
                    .child(label(name, 28., FontWeight::BOLD, theme::text()).truncate())
                    .child(label(by, 14., FontWeight::NORMAL, theme::soft()).truncate())
                    .child(div().pt(px(10.)).flex().child(button)),
            )
        });
        // A phone has little height to spare, so there the sign stands beside the words.
        let lay = move |card: gpui::Stateful<gpui::Div>| if phone { card.px(px(20.)).items_center().gap(px(16.)) } else { card.p(px(20.)).flex_col().justify_between() };
        let words = |title: &'static str, text: SharedString, name: gpui::Rgba, ink: gpui::Rgba| {
            let about = (!phone).then(|| label(text, 14., FontWeight::NORMAL, ink));
            div().flex().flex_col().gap(px(2.)).child(label(title, 20., FontWeight::BOLD, name)).children(about)
        };
        let shine = |id: &'static str| super::motion::halo(id, theme::shine().opacity(0.07), theme::skin().card);
        let liked = lay(card("home-liked", 3., 200.))
            .cursor_pointer()
            .bg(theme::liked_cover())
            .child(shine("home-liked"))
            .child(icon("heart-fill", 26., theme::bright()))
            .child(words("Liked Songs", liked.map_or("Every song you like".into(), SharedString::from), theme::bright(), theme::bright()))
            .on_click(cx.listener(|this, _, _, cx| this.go(Route::Liked, cx)));
        let signed_in = self.model.read(cx).has_spotify();
        let own = engine::files::count(self.model.read(cx).files.list.len());
        let files = lay(card("home-files", 3., 200.))
            .cursor_pointer()
            .bg(theme::lilac())
            .child(shine("home-files"))
            .child(icon("music", 26., theme::text()))
            .child(words("Your files", own.into(), theme::text(), theme::soft()))
            .on_click(cx.listener(|this, _, _, cx| this.open_files(cx)));
        let join = lay(card("home-sign-in", 3., 200.))
            .cursor_pointer()
            .bg(theme::line())
            .child(shine("home-sign-in"))
            .child(icon("link", 26., theme::soft()))
            .child(words("Sign in with Spotify", "Needs Premium".into(), theme::text(), theme::soft()))
            .on_click(cx.listener(|this, _, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.begin_spotify();
                    cx.notify();
                })
            }));
        let drift = lay(card("home-drift", 3., 200.))
            .cursor_pointer()
            .bg(theme::line())
            .child(shine("home-drift"))
            .child(icon("drift", 28., theme::text()))
            .child(words("Drift", self.model.read(cx).drift_words().into(), theme::text(), theme::soft()))
            .on_click(cx.listener(|this, _, _, cx| this.go(Route::Drift, cx)));
        div().flex().flex_wrap().gap(px(16.)).children(resume).children(signed_in.then_some(liked)).child(files).child(if signed_in { drift } else { join }).into_any_element()
    }

    /// The home page that scrolls: glass cards, or the plain ones of the newer layouts.
    pub(super) fn long_home(&mut self, glass: bool, cx: &mut Context<Self>) -> AnyElement {
        let (home, lib, error) = {
            let m = self.model.read(cx);
            (m.home.clone(), m.library.clone(), m.home_error.clone())
        };
        let room = self.main_w - 2. * page_x();
        let hello = self.hello(greeting(hour())).pb(px(6.));
        let top = if glass { self.home_cards(home.as_ref(), cx) } else { self.home_top(home.as_ref(), cx) };
        let mut body = page().child(hello).child(top);
        if let (None, Some(e)) = (&home, error) {
            body = body.child(label(SharedString::from(e), 15., FontWeight::NORMAL, theme::text_2()));
        }
        let recent = home.as_ref().map(|h| recent_cards(h, lib.as_ref(), 12)).unwrap_or_default();
        if !recent.is_empty() {
            body = body.child(section("Recently played")).child(self.card_grid("recent", recent, room, cx));
        }
        let artists: Vec<Card> = lib.iter().flat_map(|l| &l.artists).take(12).cloned().collect();
        if !artists.is_empty() {
            body = body.child(section("Your artists")).child(self.card_grid("home-artist", artists, room, cx));
        }
        if let Some(h) = home.filter(|h| !h.top.is_empty()) {
            let uris = Rc::new(h.top.iter().map(|t| t.uri.clone()).collect::<Vec<_>>());
            let rows: Vec<_> = h.top.iter().enumerate().map(|(i, t)| self.track_row(("top", i), RowKind::Numbered(i + 1), t, None, uris.clone(), cx)).collect();
            body = body.child(section("Your top songs this month")).child(div().flex().flex_col().children(rows));
        }
        let playlists: Vec<Card> = lib.iter().flat_map(|l| &l.playlists).take(12).cloned().collect();
        if !playlists.is_empty() {
            body = body.child(section("Your playlists")).child(self.card_grid("home-pl", playlists, room, cx));
        }
        if self.model.read(cx).signed_in() {
            body = body.child(div().pt(px(16.)).flex().child(super::spotify_name("home-source")));
        }
        body.into_any_element()
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::web_api::library::{Named, Recent};

    fn track(album: &str) -> Track {
        Track {
            uri: format!("spotify:track:{album}"),
            name: "t".into(),
            artists: vec![Named { name: "A".into(), uri: String::new() }],
            album: Some(Named { name: album.into(), uri: format!("spotify:album:{album}") }),
            duration_ms: 1,
            cover: None,
            art: Some("art".into()),
            added: String::new(),
        }
    }

    #[test]
    fn dates_read_like_spotify() {
        assert_eq!(day("2026-09-01").as_deref(), Some("Sep 1, 2026"));
        assert_eq!(day("2026-13-01"), None);
        assert_eq!(day("2026-00-01"), None);
        assert_eq!(day(""), None);
    }

    #[test]
    fn titles_fill_the_room_they_have() {
        assert_eq!(title_size("Liked Songs", 2000.), 54.);
        assert!(title_size("Liked Songs", 300.) > title_size("Liked Songs", 200.));
        assert_eq!(title_size(&"long ".repeat(60), 300.), 22.);
        assert!(title_size("", 300.) <= 54.);
    }

    #[test]
    fn cards_fill_the_row_without_wrapping_early() {
        assert_eq!(card_width(1136.), 172., "six across at the usual window size");
        for room in [280., 444., 460., 804., 1136., 1784.] {
            let wide = card_width(room);
            let across = ((room + CARD_GAP) / (wide + CARD_GAP)).floor();
            let left = room - across * wide - (across - 1.) * CARD_GAP;
            assert!((0. ..across).contains(&left), "{room}: {across} cards of {wide} leave {left}");
        }
    }

    #[test]
    fn the_greeting_follows_the_clock() {
        assert_eq!([4, 5, 11, 12, 17, 18, 23].map(|h| greeting(Some(h))), ["Good evening", "Good morning", "Good morning", "Good afternoon", "Good afternoon", "Good evening", "Good evening"]);
    }

    #[test]
    fn description_unfolds_only_when_it_changes_on_the_open_page() {
        let (zero, line) = (gpui::px(0.), gpui::px(26.));
        let mut d = Description::default();
        d.show("a", "hello");
        assert!(!d.ready, "a page that opens with a description shows it at once");
        assert!(d.measured(line) && d.ready);
        assert!(!d.measured(gpui::px(27.)), "pixel rounding does not restart the motion");
        assert_eq!(d.show("a", ""), zero);
        assert_eq!(d.text, "hello", "the old text stays while it folds away");
        d.show("b", "");
        assert!(d.ready && d.text.is_empty());
        assert_eq!(d.show("b", "new"), zero);
        assert!(d.measured(line));
        assert_eq!(d.show("b", "new"), line);
    }

    #[test]
    fn the_profile_header_counts_own_playlists_and_followed_artists() {
        let me = Me { id: "u".into(), name: "Sample".into(), image: Some("small".into()), art: Some("large".into()) };
        let lib = Library { artists: vec![Card::default()], ..Default::default() };
        let h = profile_header(&me, 2, Some(&lib));
        assert_eq!((h.meta.as_str(), h.image.as_deref(), h.round), ("2 playlists · 1 followed artist", Some("large"), true));
        let old = Me { art: None, ..me };
        let h = profile_header(&old, 0, None);
        assert_eq!((h.meta.as_str(), h.image.as_deref()), ("", Some("small")));
    }

    #[test]
    fn total_length_reads_like_spotify() {
        assert_eq!(total_length(47 * 60_000 + 32_000), "47 min 32 sec");
        assert_eq!(total_length(2 * 3_600_000 + 15 * 60_000 + 59_000), "about 2 hr 15 min");
        assert_eq!(total_length(0), "0 min 0 sec");
    }

    #[test]
    fn recent_cards_dedupe_use_library_and_skip_unknown_playlists() {
        let lib = Library {
            playlists: vec![Card { uri: "spotify:playlist:mine".into(), name: "Mine".into(), subtitle: String::new(), ..Default::default() }],
            ..Default::default()
        };
        let home = Home {
            recent: vec![
                Recent { context: Some("spotify:playlist:mine".into()), track: track("x") },
                Recent { context: Some("spotify:playlist:mine".into()), track: track("y") },
                Recent { context: Some("spotify:playlist:editorial".into()), track: track("z") },
                Recent { context: None, track: track("b") },
                Recent { context: Some("spotify:album:b".into()), track: track("b") },
            ],
            top: Vec::new(),
        };
        let cards = recent_cards(&home, Some(&lib), 8);
        let names: Vec<_> = cards.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["Mine", "b"]);
        assert_eq!(cards[1].image.as_deref(), Some("art"));
        assert_eq!(recent_cards(&home, Some(&lib), 1).len(), 1);
    }
}
