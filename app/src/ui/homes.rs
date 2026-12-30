//! What the home page is made of. Every layout puts these parts together in its own way.
use gpui::{AnyElement, Context, FontWeight, IntoElement, MouseButton, ParentElement, SharedString, Styled, Window, div, prelude::*, relative};

use super::layouts::HomeStyle;
use super::menu::Target;
use super::hand;
use super::pages::{RowKind, main_pill, page, recent_cards, section, soft_pill};
use super::shell::{EDGE, Shell};
use super::touch::Hot as _;
use super::zoom::{px, unpx};
use super::{Model, art, dial, icon, label, theme};
use engine::drift::genres;
use engine::nav::Route;
use engine::store::TILES;
use engine::web_api::library::{Card, Home};

const HOME_H: f32 = 176.;
const COVER: f32 = 136.;
const QUICK_H: f32 = 56.;
/// Below this width the two big cards stand below each other, or the small ones in two rows.
const BESIDE: f32 = 620.;
const FOUR: f32 = 760.;
/// How much of a cover's colour a block takes.
const WASH: f32 = 0.3;
const DRIFT_ABOUT: &str = "A new genre every few songs";

/// What the person can go on with.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Resume {
    pub title: String,
    pub about: String,
    pub cover: Option<String>,
    pub playing: bool,
    how: How,
}

#[derive(Clone, Debug, PartialEq)]
enum How {
    Toggle,
    /// The order from before the app was closed.
    Order,
    Song(String),
}

impl Model {
    fn card_of(&self, uri: &str) -> Option<&Card> {
        let l = self.library.as_ref()?;
        [&l.playlists, &l.albums, &l.artists, &l.shows].into_iter().flatten().find(|c| c.uri == uri)
    }

    pub(super) fn list_words(&self, uri: &str) -> Option<(String, Option<String>)> {
        if Route::from_uri(uri) == Some(Route::Liked) {
            return Some(("Liked Songs".into(), None));
        }
        let page = || self.pages.values().find(|p| p.header.uri == uri).map(|p| (p.header.title.clone(), p.header.image.clone()));
        self.card_of(uri).map(|c| (c.name.clone(), c.image.clone())).or_else(page).filter(|(name, _)| !name.is_empty())
    }

    pub(super) fn resume(&self) -> Option<Resume> {
        let playing = self.heard().0;
        if self.front().is_none() && self.dj_talks() {
            return Some(Resume { title: "DJ X".into(), about: "Made by Spotify".into(), cover: None, playing, how: How::Toggle });
        }
        let place = |at: usize, all: usize| format!("Song {} of {all}", at + 1);
        if let Some(song) = self.front() {
            let own = song.cover("large").map(str::to_owned);
            let order = self.mixing.mix.as_ref().filter(|_| self.mixing.drift.is_none());
            let list = order.and_then(|m| m.list.clone()).or_else(|| self.playback.context.as_ref().map(|c| c.uri.clone()));
            let at = order.map(|m| (m.place(), m.len())).or_else(|| {
                let page = self.pages.values().find(|p| Some(&p.header.uri) == list.as_ref() && p.complete)?;
                Some((page.tracks.iter().position(|t| t.uri == song.uri)?, page.tracks.len()))
            });
            if let (Some((title, cover)), Some((at, all))) = (list.as_deref().and_then(|l| self.list_words(l)), at) {
                return Some(Resume { title, about: place(at, all), cover: cover.or(own), playing, how: How::Toggle });
            }
            return Some(Resume { title: song.name().to_owned(), about: song.artists(), cover: own, playing, how: How::Toggle });
        }
        if let Some(mix) = &self.mixing.before
            && let Some((title, cover)) = mix.list.as_deref().and_then(|l| self.list_words(l))
        {
            let cover = cover.or_else(|| self.known_track(mix.now()).and_then(|t| t.art.or(t.cover)));
            return Some(Resume { title, about: place(mix.place(), mix.len()), cover, playing: false, how: How::Order });
        }
        let last = &self.home.as_ref()?.recent.first()?.track;
        Some(Resume { title: last.name.clone(), about: last.artist_line(), cover: last.art.clone().or(last.cover.clone()), playing: false, how: How::Song(last.uri.clone()) })
    }

    pub(super) fn go_on(&mut self, with: &Resume, cx: &mut Context<Self>) {
        match &with.how {
            How::Toggle => self.toggle_play(),
            How::Order => self.go_on_with_order(),
            How::Song(uri) => self.play_in(None, vec![uri.clone()], uri.clone()),
        }
        self.tell_if_waiting(cx);
        cx.notify();
    }

    /// Where Drift would start now, so the dial already shows it.
    pub(super) fn drift_words(&self) -> String {
        self.dial().map_or_else(|| DRIFT_ABOUT.to_owned(), |d| genres()[d.genre].name.to_owned())
    }
}

/// One block on the home page of the Tiles layout.
struct Block {
    name: String,
    about: String,
    face: Face,
    tint: gpui::Rgba,
    act: Act,
}

enum Face {
    Cover(Option<String>, bool),
    Liked,
    Files,
    Dial,
    Dj,
}

#[derive(Clone)]
enum Act {
    Resume(Resume),
    Go(Route),
    Files,
    SignIn,
    Dj,
    Play(String),
}

impl Shell {
    pub(super) fn home_page(&mut self, window: &Window, cx: &mut Context<Self>) -> (AnyElement, bool) {
        match (super::room::phone(), super::layouts::now().home()) {
            (_, HomeStyle::Glass) => (self.long_home(true, cx), true),
            (true, HomeStyle::Cards) => (self.phone_home(cx), true),
            (true, HomeStyle::Blocks) => (self.phone_blocks(cx), true),
            (_, HomeStyle::Cards) => (self.long_home(false, cx), true),
            (_, HomeStyle::Blocks) => (self.blocks(window, cx), false),
        }
    }

    fn run(&mut self, act: &Act, cx: &mut Context<Self>) {
        match act.clone() {
            Act::Resume(with) => self.model.update(cx, |m, cx| m.go_on(&with, cx)),
            Act::Go(route) => self.go(route, cx),
            Act::Files => self.open_files(cx),
            Act::SignIn => self.model.update(cx, |m, cx| {
                m.begin_spotify();
                cx.notify();
            }),
            Act::Dj => self.model.update(cx, |m, cx| {
                m.play_dj();
                m.tell_if_waiting(cx);
                cx.notify();
            }),
            Act::Play(uri) => self.play(Some(uri), Vec::new(), String::new(), cx),
        }
    }

    /// Playlists for the small places: the ones that were played last, then the rest of the library.
    fn near(&self, home: Option<&Home>, most: usize, cx: &Context<Self>) -> Vec<Card> {
        let m = self.model.read(cx);
        let mut out = home.map(|h| super::pages::recent_cards(h, m.library.as_ref(), most)).unwrap_or_default();
        let rest = m.library.iter().flat_map(|l| l.playlists.iter().chain(&l.albums));
        for card in rest {
            if out.len() >= most {
                break;
            }
            if !out.iter().any(|c| c.uri == card.uri) {
                out.push(card.clone());
            }
        }
        out
    }

    /// The two big cards and the small places below them.
    pub(super) fn home_top(&mut self, home: Option<&Home>, cx: &mut Context<Self>) -> AnyElement {
        let room = self.main_w - 2. * super::room::page_x();
        let (resume, signed_in, drift) = {
            let m = self.model.read(cx);
            (m.resume(), m.has_spotify(), m.drift_words())
        };
        let on = self.model.read(cx).dial().is_some();
        let card = |id: &'static str, grow: f32| {
            theme::liquid(div(), theme::skin().card)
                .id(id)
                .debug_selector(move || id.into())
                .relative()
                .flex_grow(grow)
                .flex_basis(px(0.))
                .min_w(px(if room < BESIDE { room } else { 0. }))
                .h(px(HOME_H))
                .p(px(20.))
                .flex()
                .items_center()
                .gap(px(20.))
                .overflow_hidden()
        };
        let resume = resume.map(|with| {
            let picture = self.resume_picture(&with, COVER, cx);
            let (sign, text) = if with.playing { ("pause", "Pause") } else { ("play", "Continue") };
            let (title, about) = (with.title.clone(), with.about.clone());
            let button = main_pill("home-resume", sign, text).on_click(cx.listener(move |this, _, _, cx| this.run(&Act::Resume(with.clone()), cx)));
            let words = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(label(title, 23., FontWeight::BOLD, theme::text()).truncate())
                .child(label(about, 14., FontWeight::NORMAL, theme::soft()).truncate())
                .child(div().pt(px(8.)).flex().child(button));
            card("home-song", 4.).child(picture).child(words)
        });
        let drift = signed_in.then(|| {
            let button = soft_pill("home-drift-go", if on { "Open Drift" } else { "Start drifting" }).on_click(cx.listener(move |this, _, _, cx| {
                if !on {
                    this.model.update(cx, |m, cx| {
                        m.drift(None);
                        m.tell_if_waiting(cx);
                    });
                }
                this.go(Route::Drift, cx);
            }));
            card("home-drift", 3.)
                .justify_between()
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(label("Drift", 23., FontWeight::BOLD, theme::text()))
                        .child(label(drift, 14., FontWeight::NORMAL, theme::soft()))
                        .child(div().pt(px(8.)).flex().child(button)),
                )
                .child(dial::sign(if room > 1000. { 180. } else { 110. }, if room > 1000. { 84. } else { 54. }))
        });
        let small = self.quick_places(home, room, cx);
        let big = div().w_full().flex().flex_wrap().gap(px(16.)).children(resume).children(drift);
        div().flex().flex_col().gap(px(24.)).child(big).child(small).into_any_element()
    }

    /// The DJ has no cover while it talks.
    fn resume_picture(&self, with: &Resume, size: f32, cx: &mut Context<Self>) -> AnyElement {
        if self.model.read(cx).front().is_none() && self.model.read(cx).dj_talks() {
            return super::dj::tile(size);
        }
        let cover = self.model.update(cx, |m, _| m.cover(with.cover.as_deref()));
        art(cover, px(size), false)
    }

    /// Small buttons for the lists that someone opens most.
    fn quick_places(&mut self, home: Option<&Home>, room: f32, cx: &mut Context<Self>) -> AnyElement {
        let signed_in = self.model.read(cx).has_spotify();
        let mut places: Vec<(String, Face, Act)> = Vec::new();
        if signed_in {
            places.push(("Liked Songs".into(), Face::Liked, Act::Go(Route::Liked)));
        }
        places.push(("Your files".into(), Face::Files, Act::Files));
        if signed_in {
            let near = self.near(home, 6, cx);
            // The big card and the covers below already show the newest ones.
            let own = near.into_iter().filter(|c| c.uri.starts_with("spotify:playlist:")).take(2);
            places.extend(own.map(|c| (c.name, Face::Cover(c.thumb.or(c.image), c.round), Route::from_uri(&c.uri).map_or(Act::Play(c.uri.clone()), Act::Go))));
        } else {
            places.push(("Sign in with Spotify".into(), Face::Dial, Act::SignIn));
        }
        let across = if room >= FOUR { 4. } else { 2. };
        let wide = ((room - 12. * (across - 1.)) / across).floor();
        let small = places.into_iter().enumerate().map(|(i, (name, face, act))| {
            div()
                .id(("home-place", i))
                .debug_selector(move || format!("home-place-{i}"))
                .relative()
                .w(px(wide))
                .h(px(QUICK_H))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(px(8.))
                .overflow_hidden()
                .bg(theme::haze())
                .cursor_pointer()
                .hot(theme::key())
                .child(self.face(&face, QUICK_H, cx))
                .child(label(name, 14., FontWeight::SEMIBOLD, theme::text()).flex_1().min_w_0().truncate())
                .on_click(cx.listener(move |this, _, _, cx| this.run(&act, cx)))
                .into_any_element()
        });
        div().flex().flex_wrap().gap(px(12.)).children(small.collect::<Vec<_>>()).into_any_element()
    }

    /// The header of Home on a phone, with the way to the settings. Tiles also has a button for moving its blocks.
    fn phone_head(&self, blocks: bool, cx: &mut Context<Self>) -> gpui::Div {
        let button = |id: &'static str, sign: &'static str, on: bool| {
            div().id(id).debug_selector(move || id.into()).size(px(44.)).flex_none().flex().items_center().justify_center().rounded_full().cursor_pointer().when(on, |d| d.bg(theme::key())).hot(theme::haze()).child(icon(sign, 22., if on { theme::accent() } else { theme::text() }))
        };
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .mr(px(-8.))
            .child(self.hello(super::pages::greeting(super::pages::hour())).flex_1().min_w_0())
            .when(blocks, |d| d.child(button("edit-blocks", "grid", self.moving_blocks).on_click(cx.listener(|this, _, _, cx| this.move_blocks(cx)))))
            .child(button("home-settings", "sliders", false).on_click(cx.listener(|this, _, _, cx| this.visit_settings(cx))))
    }

    /// Home on a phone in the layouts without glass.
    fn phone_home(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (home, lib, error) = {
            let m = self.model.read(cx);
            (m.home.clone(), m.library.clone(), m.home_error.clone())
        };
        let kind = super::layouts::kind();
        let room = self.main_w - 2. * super::room::page_x();
        let mut body = page().child(self.phone_head(false, cx));
        // Stage has the song above the page, and Library has the playlists beside it.
        if hand::now().dock != hand::Dock::Buttons
            && let Some(with) = self.model.read(cx).resume()
        {
            body = body.child(self.phone_resume(with, room, cx));
        }
        if kind != super::layouts::Kind::Library || !hand::now().lists {
            body = body.child(self.quick_places(home.as_ref(), room, cx));
        }
        if let (None, Some(e)) = (&home, error) {
            body = body.child(label(SharedString::from(e), 15., FontWeight::NORMAL, theme::text_2()));
        }
        let recent = home.as_ref().map(|h| recent_cards(h, lib.as_ref(), 12)).unwrap_or_default();
        if !recent.is_empty() {
            body = body.child(section("Recently played")).child(self.card_row("recent-row", recent, cx));
        }
        if let Some(h) = home.filter(|h| !h.top.is_empty()) {
            let uris = std::rc::Rc::new(h.top.iter().map(|t| t.uri.clone()).collect::<Vec<_>>());
            let rows: Vec<_> = h.top.iter().enumerate().map(|(i, t)| self.track_row(("top", i), RowKind::Numbered(i + 1), t, None, uris.clone(), cx)).collect();
            body = body.child(section("Your top songs")).child(div().flex().flex_col().children(rows));
        }
        if self.model.read(cx).signed_in() {
            body = body.child(div().pt(px(16.)).flex().child(super::spotify_name("home-source")));
        }
        body.into_any_element()
    }

    fn phone_resume(&mut self, with: Resume, room: f32, cx: &mut Context<Self>) -> AnyElement {
        let size = if room < 260. { 72. } else { 96. };
        let picture = self.resume_picture(&with, size, cx);
        let (sign, text) = if with.playing { ("pause", "Pause") } else { ("play", "Continue") };
        let (title, about) = (with.title.clone(), with.about.clone());
        let button = main_pill("home-resume", sign, text).on_click(cx.listener(move |this, _, _, cx| this.run(&Act::Resume(with.clone()), cx)));
        theme::liquid(div(), theme::skin().card)
            .debug_selector(|| "home-song".into())
            .p(px(14.))
            .flex()
            .items_center()
            .gap(px(14.))
            .child(picture)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(label(title, 18., FontWeight::BOLD, theme::text()).truncate())
                    .child(label(about, 13., FontWeight::NORMAL, theme::soft()).truncate())
                    .child(div().pt(px(10.)).flex().child(button)),
            )
            .into_any_element()
    }

    /// Covers in one row, which a finger pushes sideways.
    fn card_row(&mut self, id: &'static str, cards: Vec<Card>, cx: &mut Context<Self>) -> AnyElement {
        const WIDE: f32 = 136.;
        let edge = super::room::page_x();
        let covers: Vec<_> = self.model.update(cx, |m, _| cards.iter().map(|c| m.cover(c.image.as_deref())).collect());
        let cards = cards.into_iter().zip(covers).enumerate().map(|(i, (c, cover))| {
            let (route, uri, held) = (Route::from_uri(&c.uri), c.uri.clone(), c.clone());
            div()
                .id((id, i))
                .w(px(WIDE))
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(8.))
                .cursor_pointer()
                .child(self.hero(c.uri.clone(), super::hero::Rank::Row, cover, WIDE, c.round))
                .child(
                    div()
                        .min_w_0()
                        .child(label(c.name, 14., FontWeight::SEMIBOLD, theme::text()).truncate())
                        .child(label(c.subtitle, 13., FontWeight::NORMAL, theme::text_2()).truncate()),
                )
                .on_click(cx.listener(move |this, _, _, cx| match route.clone() {
                    Some(r) => this.go(r, cx),
                    None => this.play(Some(uri.clone()), Vec::new(), String::new(), cx),
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| this.open_menu(e.position, Target::Card(held.clone()), cx)))
        });
        let cards: Vec<_> = cards.collect();
        div().mx(px(-edge)).child(div().id(id).debug_selector(move || id.into()).px(px(edge)).flex().gap(px(14.)).overflow_x_scroll().children(super::touch::rides(id)).children(cards)).into_any_element()
    }

    /// The blocks of Tiles on a phone: the song across the whole page, and the others beside each other.
    fn phone_blocks(&mut self, cx: &mut Context<Self>) -> AnyElement {
        const SONG_H: f32 = 252.;
        const HIGH: f32 = 132.;
        const GAP: f32 = 12.;
        let hand = hand::now();
        let playing = hand.song == hand::Song::Block;
        // On its side the phone already shows the song next to the page.
        let beside = hand.song == hand::Song::Side;
        let room = self.main_w - 2. * super::room::page_x();
        let half = ((room - GAP) / 2.).floor();
        let (order, dj, home, lib, signed_in) = {
            let m = self.model.read(cx);
            (m.prefs.tiles(), m.prefs.dj_x && m.has_spotify(), m.home.clone(), m.library.clone(), m.signed_in())
        };
        let mut all = self.block_list(cx);
        // The first four are always the same places. The last one is DJ X, or a list that was played not long ago.
        let shown = [0, 1, 2, 3, if dj { 7 } else { 4 }];
        let mut places: Vec<(usize, u8)> = order.iter().enumerate().map(|(at, &what)| (at, what)).filter(|(_, what)| shown.contains(&usize::from(*what)) && if *what == 0 { !beside } else { all[usize::from(*what)].is_some() }).collect();
        let song = places.iter().position(|(_, what)| *what == 0);
        if let Some(i) = song.filter(|i| i % 2 == 1) {
            // Half a row would stay empty before it.
            let to = (i + 1).min(places.len() - 1);
            places.swap(i, to);
        }
        let blocks: Vec<_> = places
            .into_iter()
            .map(|(at, what)| {
                if what > 0 || !playing {
                    let block = all.get_mut(usize::from(what)).and_then(Option::take);
                    let wide = if what == 0 { room } else { half };
                    return self.block_card(at, block, (wide, HIGH), what == 0, cx).relative().into_any_element();
                }
                let ring = if self.held_block == Some(at) { theme::accent() } else { theme::track() };
                let cover = self.moving_blocks.then(|| {
                    div().id(("block", at)).absolute().inset_0().rounded(px(theme::skin().card)).border_2().border_color(ring).occlude().cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.press_block(at, cx)))
                });
                div().debug_selector(|| "player".into()).relative().w(px(room)).h(px(SONG_H)).child(self.bar.clone()).children(cover).into_any_element()
            })
            .collect();
        let recent = home.as_ref().map(|h| recent_cards(h, lib.as_ref(), 5)).unwrap_or_default();
        let small = ((room - 32. - 4. * 8.) / 5.).floor();
        let covers: Vec<_> = self.model.update(cx, |m, _| recent.iter().map(|c| m.cover(c.image.as_deref())).collect());
        let recent = (!recent.is_empty()).then(|| {
            let row = recent.into_iter().zip(covers).enumerate().map(|(i, (c, cover))| {
                let act = Route::from_uri(&c.uri).map_or(Act::Play(c.uri.clone()), Act::Go);
                div().id(("block-recent", i)).cursor_pointer().child(art(cover, px(small), c.round)).on_click(cx.listener(move |this, _, _, cx| this.run(&act, cx)))
            });
            theme::pane(div(), theme::skin().card).p(px(16.)).flex().flex_col().gap(px(12.)).child(label("Recently played", 15., FontWeight::BOLD, theme::text())).child(div().flex().gap(px(8.)).children(row.collect::<Vec<_>>()))
        });
        let mut body = page().child(self.phone_head(true, cx)).child(div().flex().flex_wrap().gap(px(GAP)).children(blocks)).children(recent);
        if signed_in {
            body = body.child(div().pt(px(8.)).flex().child(super::spotify_name("home-source")));
        }
        body.into_any_element()
    }

    fn face(&self, face: &Face, size: f32, cx: &mut Context<Self>) -> AnyElement {
        match face {
            Face::Cover(url, round) => {
                let cover = self.model.update(cx, |m, _| m.cover(url.as_deref()));
                art(cover, px(size), *round)
            }
            Face::Liked => super::library::liked_tile(size),
            Face::Files => super::files::tile(size),
            Face::Dj => super::dj::tile(size),
            Face::Dial => div().size(px(size)).flex_none().flex().items_center().justify_center().child(icon("link", size * 0.4, theme::soft())).into_any_element(),
        }
    }

    fn block_list(&mut self, cx: &mut Context<Self>) -> Vec<Option<Block>> {
        let (home, resume, signed_in, dj, drift, liked, files) = {
            let m = self.model.read(cx);
            let liked = m.pages.get(&Route::Liked).map(|p| p.header.meta.clone()).unwrap_or_default();
            (m.home.clone(), m.resume(), m.has_spotify(), m.prefs.dj_x, m.drift_words(), liked, m.files.list.len())
        };
        let mut near = self.near(home.as_ref(), TILES, cx).into_iter();
        let tint = |url: Option<&str>, cx: &mut Context<Self>| self.model.update(cx, |m, cx| m.tint(url, cx)).unwrap_or(theme::selected());
        let from_card = |c: Card, tint: gpui::Rgba| Block {
            act: Route::from_uri(&c.uri).map_or(Act::Play(c.uri.clone()), Act::Go),
            face: Face::Cover(c.image.or(c.thumb), c.round),
            name: c.name,
            about: c.subtitle,
            tint,
        };
        let mut next = |cx: &mut Context<Self>| {
            let c = near.next()?;
            let ink = tint(c.image.as_deref().or(c.thumb.as_deref()), cx);
            Some(from_card(c, ink))
        };
        let song = match resume {
            Some(with) => {
                let ink = self.model.update(cx, |m, cx| m.tint(with.cover.as_deref(), cx)).unwrap_or(theme::selected());
                let talks = self.model.read(cx).front().is_none() && self.model.read(cx).dj_talks();
                let face = if talks { Face::Dj } else { Face::Cover(with.cover.clone(), false) };
                Some(Block { name: with.title.clone(), about: with.about.clone(), face, tint: ink, act: Act::Resume(with) })
            }
            None => next(cx),
        };
        let own = Block { name: "Your files".into(), about: engine::files::count(files), face: Face::Files, tint: theme::selected(), act: Act::Files };
        if !signed_in {
            let join = Block { name: "Sign in with Spotify".into(), about: "Needs Premium".into(), face: Face::Dial, tint: theme::liked(), act: Act::SignIn };
            return vec![song, Some(join), Some(own), None, None, None, None, None];
        }
        let drift = Block { name: "Drift".into(), about: drift, face: Face::Dial, tint: theme::liked(), act: Act::Go(Route::Drift) };
        let liked = Block { name: "Liked Songs".into(), about: liked, face: Face::Liked, tint: theme::liked(), act: Act::Go(Route::Liked) };
        let mut out = vec![song, Some(drift), Some(liked), Some(own), next(cx), next(cx), next(cx)];
        out.push(if dj { Some(Block { name: "DJ X".into(), about: "Made by Spotify".into(), face: Face::Dj, tint: theme::dj(), act: Act::Dj }) } else { next(cx) });
        out
    }

    /// Eight blocks that fill the page. The first two places are bigger than the others.
    fn blocks(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let frame = super::room::now();
        let (wide, tall) = (self.main_w - 2. * frame.page_x, unpx(window.viewport_size().height) - self.frame.above - self.frame.below);
        let (w, h) = (((wide - 3. * EDGE) / 4.).floor(), ((tall - 2. * EDGE) / 3.).floor());
        let order = self.model.read(cx).prefs.tiles();
        let mut all = self.block_list(cx);
        let blocks: Vec<_> = (0..TILES)
            .map(|at| {
                let block = all.get_mut(usize::from(order[at])).and_then(Option::take);
                let (col, row, across, down) = match at {
                    0 => (0., 0., 2., 2.),
                    1 => (2., 0., 2., 1.),
                    2 | 3 => (at as f32, 1., 1., 1.),
                    _ => (at as f32 - 4., 2., 1., 1.),
                };
                let (bw, bh) = (w * across + EDGE * (across - 1.), h * down + EDGE * (down - 1.));
                self.block_card(at, block, (bw, bh), at == 1, cx).absolute().left(px(col * (w + EDGE))).top(px(row * (h + EDGE))).into_any_element()
            })
            .collect();
        div().relative().mx(px(frame.page_x)).flex_1().children(blocks).into_any_element()
    }

    /// One block. A long one has its words beside the picture.
    fn block_card(&mut self, at: usize, block: Option<Block>, (bw, bh): (f32, f32), long: bool, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let (moving, held) = (self.moving_blocks, self.held_block);
        let ring = if !moving { theme::accent().opacity(0.) } else if held == Some(at) { theme::accent() } else { theme::track() };
        let place = div()
            .id(("block", at))
            .debug_selector(move || format!("block-{at}"))
            .w(px(bw))
            .h(px(bh))
            .rounded(px(theme::skin().card))
            .border_2()
            .border_color(ring)
            .overflow_hidden();
        let Some(b) = block else {
            return place.bg(theme::haze()).when(moving, |d| d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.press_block(at, cx))));
        };
        let (big, small) = if long { (22., 14.) } else if bh > 300. { (26., 14.) } else { (15., 13.) };
        // The words need this much below the cover.
        let picture = if long { (bh - 2. * 16.).min(bw * 0.42) } else { (bh - 32. - big * 1.3 - small * 1.4 - 12.).min(bw - 32.) }.max(32.);
        let face = match &b.face {
            Face::Dial if b.name == "Drift" => dial::sign(if long { picture.max(120.) } else { (bw - 32.).min(picture * 1.9) }, if long { picture * 0.55 } else { picture * 0.8 }),
            face => self.face(face, picture.floor(), cx),
        };
        let words = div()
            .min_w_0()
            .child(label(b.name, big, FontWeight::BOLD, theme::text()).line_height(relative(1.25)).truncate())
            .when(!super::room::phone(), |d| d.child(label(b.about, small, FontWeight::NORMAL, theme::soft()).truncate()));
        let act = b.act.clone();
        let card = match &b.act {
            Act::Go(r) => self.model.read(cx).card_at(r),
            _ => None,
        };
        place
            .p(px(14.))
            .flex()
            .map(|d| if long { d.items_center().gap(px(20.)) } else { d.flex_col().justify_between() })
            .bg(theme::mix(theme::over(theme::card(), theme::base()), b.tint, WASH))
            .cursor_pointer()
            .child(super::motion::halo(("block", at), theme::haze(), theme::skin().card))
            .child(face)
            .child(words)
            .on_click(cx.listener(move |this, _, _, cx| if this.moving_blocks { this.press_block(at, cx) } else { this.run(&act, cx) }))
            .when_some(card, |d, card| {
                d.on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| this.open_menu(e.position, Target::Card(card.clone()), cx)))
            })
    }

    pub(super) fn move_blocks(&mut self, cx: &mut Context<Self>) {
        self.moving_blocks = !self.moving_blocks;
        self.held_block = None;
        if self.moving_blocks {
            self.model.update(cx, |m, cx| m.show_notice("Pick two blocks to swap them".into(), cx));
        }
        cx.notify();
    }

    fn press_block(&mut self, at: usize, cx: &mut Context<Self>) {
        match self.held_block.take() {
            None => self.held_block = Some(at),
            Some(other) => self.model.update(cx, |m, cx| {
                m.prefs.swap_tiles(other, at);
                cx.notify();
            }),
        }
        cx.notify();
    }

    pub(super) fn hello(&self, text: &'static str) -> gpui::Div {
        let size = if super::room::phone() { 28. } else { theme::skin().title };
        label(SharedString::new_static(text), size, FontWeight::BOLD, theme::text()).line_height(relative(1.1))
    }
}

impl Model {
    fn card_at(&self, route: &Route) -> Option<Card> {
        let key = super::hero::key_of(route)?;
        self.card_of(&key).cloned()
    }
}
