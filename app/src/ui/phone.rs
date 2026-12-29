//! The app in a hand: the page, the song and the buttons, put together the way the layout wants them.
use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, relative};

use super::hand::{self, Dock, EDGE, GAP, LIP, MINI, NAV, POST, STRIP, Song};
use super::layouts::parts::Spot;
use super::player_bar::{Open, PlayerBar};
use super::room;
use super::shell::Shell;
use super::touch::{Hot as _, steady};
use super::zoom::px;
use super::{Model, SideTab, art, icon, label, theme};
use engine::nav::Route;
use engine::player::Repeat;
use engine::state::fmt_time;

/// The least a finger needs.
const TAP: f32 = 44.;
const SMALL_COVER: f32 = 48.;
/// How much of a cover's colour the song's own block takes.
const WASH: f32 = 0.3;

/// Where a button at the bottom leads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum To {
    Place(Spot),
    Search,
    Files,
}

impl To {
    fn id(self) -> &'static str {
        match self {
            Self::Place(Spot::Home) => "nav-home",
            Self::Place(Spot::Drift) => "nav-drift",
            Self::Place(Spot::Settings) => "nav-settings",
            Self::Place(_) => "nav-library",
            Self::Search => "nav-search",
            Self::Files => "nav-files",
        }
    }

    fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::Place(spot) => (spot.sign(), spot.name()),
            Self::Search => ("search", "Search"),
            Self::Files => ("music", "Your files"),
        }
    }
}

impl Shell {
    fn go_to(&mut self, to: To, window: &mut gpui::Window, cx: &mut Context<Self>) {
        match to {
            To::Place(Spot::Settings) => self.visit_settings(cx),
            To::Place(spot) => self.go(spot.route(), cx),
            To::Search => self.visit_search(window, cx),
            To::Files => self.open_files(cx),
        }
    }

    /// The buttons that lead to the places. While someone signs in there are only two.
    fn places(&self, dock: Dock, cx: &Context<Self>) -> Vec<To> {
        if self.signing_in(cx) {
            return vec![To::Place(Spot::Home), To::Place(Spot::Settings)];
        }
        let mut out = vec![To::Place(Spot::Home), To::Search];
        if self.leads_to(Spot::Drift, cx) {
            out.push(To::Place(Spot::Drift));
        }
        out.push(if self.model.read(cx).signed_in() { To::Place(Spot::Library) } else { To::Files });
        // Everywhere else this is at the top of Home.
        if dock == Dock::Pills {
            out.push(To::Place(Spot::Settings));
        }
        out
    }

    fn nav(&self, dock: Dock, lying: bool, cx: &mut Context<Self>) -> AnyElement {
        let route = self.model.read(cx).history.current().clone();
        let here = Spot::of(&route);
        let places = self.places(dock, cx).into_iter().map(|to| {
            let on = match to {
                To::Place(spot) => here == Some(spot),
                To::Search => matches!(route, Route::Search(_)),
                To::Files => matches!(route, Route::Files(_)),
            };
            let ink = if on { theme::accent() } else { theme::soft() };
            let (id, (sign, name)) = (to.id(), to.words());
            let radius = if dock == Dock::Blocks { 18. } else { NAV / 2. - 5. };
            let light = super::motion::over((id, 0usize), div().absolute().left_0().right_0().top(px(5.)).bottom(px(5.)), move |t| {
                div().size_full().rounded(px(radius)).bg(theme::haze().opacity(t)).into_any_element()
            });
            div()
                .id(id)
                .debug_selector(move || id.into())
                .relative()
                .map(|d| if lying { d.w_full().h(px(56.)) } else { d.flex_1().h_full() })
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(3.))
                .when(dock == Dock::Blocks, |d| theme::pane(d, 18.))
                .child(light)
                .child(icon(sign, 22., ink))
                .child(label(name, 11., FontWeight::SEMIBOLD, ink).whitespace_nowrap())
                .on_click(cx.listener(move |this, _, window, cx| this.go_to(to, window, cx)))
        });
        let row = div().debug_selector(|| "nav".into()).flex_none().flex().occlude().children(steady()).children(places.collect::<Vec<_>>());
        if lying {
            return row.w_full().h_full().flex_col().justify_center().gap(px(if dock == Dock::Blocks { 6. } else { 2. })).into_any_element();
        }
        let row = row.w_full().h(px(NAV));
        match dock {
            Dock::Pills => theme::docked(row, NAV / 2.).px(px(8.)),
            Dock::Blocks => row.gap(px(GAP)),
            _ => row.px(px(6.)),
        }
        .into_any_element()
    }

    /// The covers of the playlists, always beside the page.
    fn strip(&mut self, cx: &mut Context<Self>) -> AnyElement {
        const COVER: f32 = 52.;
        let current = self.model.read(cx).history.current().clone();
        let dj = { let m = self.model.read(cx); m.prefs.dj_x.then(|| m.plays_dj()) };
        let lists: Vec<_> = self.model.update(cx, |m, _| {
            let Some(lib) = m.library.clone() else { return Vec::new() };
            let all = lib.playlists.into_iter().chain(lib.albums).collect();
            super::library::lib_view(all, super::shell::LibSort::Recents, "", &m.prefs.pins).into_iter().map(|c| (Route::from_uri(&c.uri), m.cover(c.thumb.as_deref()), c)).collect()
        });
        let place = |id: gpui::ElementId, on: bool, cover: AnyElement| {
            let mark = on.then(|| div().absolute().left_0().top(px(14.)).bottom(px(14.)).w(px(4.)).rounded(px(2.)).bg(theme::accent()));
            div().id(id).relative().w_full().h(px(68.)).flex_none().flex().items_center().justify_center().cursor_pointer().hot(theme::haze()).children(mark).child(cover)
        };
        let liked = place("strip-liked".into(), current == Route::Liked, super::library::liked_tile(COVER)).on_click(cx.listener(|this, _, _, cx| this.go(Route::Liked, cx)));
        let dj = dj.map(|on| {
            place("strip-dj".into(), on, super::dj::tile(COVER)).on_click(cx.listener(|this, _, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.play_dj();
                    m.tell_if_waiting(cx);
                    cx.notify();
                })
            }))
        });
        let files = place("strip-files".into(), matches!(current, Route::Files(_)), super::files::tile(COVER)).on_click(cx.listener(|this, _, _, cx| this.open_files(cx)));
        let rows: Vec<_> = lists
            .into_iter()
            .enumerate()
            .map(|(i, (route, cover, card))| {
                let held = card.clone();
                place(("strip", i).into(), route.is_some() && route.as_ref() == Some(&current), art(cover, px(COVER), card.round))
                    .on_click(cx.listener(move |this, _, _, cx| match &route {
                        Some(r) => this.go(r.clone(), cx),
                        None => this.play(Some(card.uri.clone()), Vec::new(), String::new(), cx),
                    }))
                    .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| this.open_menu(e.position, super::menu::Target::Card(held.clone()), cx)))
            })
            .collect();
        div()
            .id("strip")
            .debug_selector(|| "strip".into())
            .size_full()
            .overflow_y_scroll()
            .children(super::touch::rides("strip"))
            .flex()
            .flex_col()
            .child(liked)
            .children(dj)
            .child(files)
            .children(rows)
            .into_any_element()
    }

    /// Everything on a phone: the page with the song and the buttons around it, or the big player over it.
    pub(super) fn phone_frame(&mut self, main: AnyElement, bare: bool, toast: Option<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let (room, hand, f) = (room::now(), hand::now(), self.frame);
        let (above, right, _, left) = room.covered;
        let screen = div().relative().size_full();
        if self.model.read(cx).side_open && !bare {
            let whole = self.big_player(cx);
            return screen.child(super::menu::slide(whole, "sheet-in", 0., 60.)).children(toast).into_any_element();
        }
        let page = div().absolute().top(px(f.above)).bottom_0().left(px(f.left)).right(px(f.right)).flex().child(main);
        if bare {
            return screen.child(page).children(toast).into_any_element();
        }
        let bar = self.bar.clone();
        let song = move || div().debug_selector(|| "player".into()).occlude().w_full().children(steady()).child(bar.clone());
        if hand.lying {
            let beside = (hand.song != Song::None).then(|| div().absolute().left(px(left)).top(px(above)).bottom(px(room.low)).w(px(f.left - left)).child(song().h_full()));
            let post = div().absolute().right(px(right)).top(px(above)).bottom(px(room.low)).w(px(POST)).px(px(4.)).child(self.nav(hand.dock, true, cx));
            return screen.child(page).children(beside).child(post).children(toast).into_any_element();
        }
        let strip = hand.lists.then(|| {
            let foot = f.floor - EDGE;
            div().absolute().left(px(left)).top_0().bottom(px(foot)).w(px(STRIP)).pt(px(above + 4.)).bg(theme::panel()).border_r_1().border_color(theme::line()).occlude().child(self.strip(cx))
        });
        let row = (hand.song == Song::Row).then(&song);
        let nav = self.nav(hand.dock, false, cx);
        let edges = div().absolute().left(px(left)).right(px(right));
        // A list never ends in the middle of a line right above the buttons.
        let fade = |high: f32| {
            let ink = theme::base();
            div().absolute().left_0().right_0().bottom_0().h(px(high)).bg(gpui::linear_gradient(0., gpui::linear_color_stop(ink, 0.6), gpui::linear_color_stop(ink.opacity(0.), 1.)))
        };
        match hand.dock {
            Dock::Card => {
                let card = theme::docked(div(), 22.).w_full().flex().flex_col().children(row).child(nav);
                screen.child(page).child(fade(f.floor + 16.)).child(edges.px(px(GAP)).bottom(px(room.low + GAP)).child(card)).children(toast)
            }
            Dock::Bar => {
                let bar = div().w_full().pb(px(room.low)).bg(theme::over(theme::panel(), theme::base())).border_t_1().border_color(theme::line()).occlude().flex().flex_col().children(row).child(nav);
                screen.child(page).children(strip).child(div().absolute().left_0().right_0().bottom_0().pl(px(left)).pr(px(right)).child(bar)).children(toast)
            }
            Dock::Buttons => {
                let bar = div().w_full().pb(px(room.low)).bg(theme::over(theme::panel(), theme::base())).border_t_1().border_color(theme::line()).occlude().child(nav);
                let lip = f.above - LIP;
                let shown = hand.song != Song::None;
                let under = shown.then(|| div().absolute().left_0().right_0().top(px(lip)).bottom_0().rounded_t(px(LIP)).bg(theme::over(theme::panel(), theme::base())).border_t_1().border_color(theme::line()));
                let small = row.map(|row| edges.top(px(above + GAP)).child(row));
                let big = (hand.song == Song::Big).then(|| div().absolute().left(px(left)).right(px(right)).top(px(above)).h(px(lip - above)).child(song().h_full()));
                // A search keeps the song small, so there is nothing to choose there.
                let choice = shown && room.keys == 0. && !matches!(self.model.read(cx).history.current(), Route::Search(_));
                let handle = choice.then(|| self.handle(hand.song == Song::Big, lip, cx));
                screen.children(under).child(page).children(big).children(small).children(handle).child(div().absolute().left_0().right_0().bottom_0().pl(px(left)).pr(px(right)).child(bar)).children(toast)
            }
            Dock::Pills | Dock::Blocks => {
                let dock = div().w_full().flex().flex_col().gap(px(GAP)).children(row).child(nav);
                screen.child(page).when(hand.dock == Dock::Blocks, |d| d.child(fade(f.floor + 16.))).child(edges.px(px(EDGE)).bottom(px(room.low + EDGE)).child(dock)).children(toast)
            }
        }
        .into_any_element()
    }

    /// Makes the song above the page small, or big again.
    fn handle(&self, big: bool, at: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let held = div()
            .id("song-size")
            .debug_selector(|| "song-size".into())
            .w(px(120.))
            .h(px(TAP))
            .flex()
            .justify_center()
            .occlude()
            .cursor_pointer()
            .child(div().mt(px(18.)).w(px(36.)).h(px(4.)).rounded(px(2.)).bg(theme::soft()))
            .on_click(cx.listener(|this, _, _, cx| {
                this.song_small = !this.song_small;
                cx.notify();
            }));
        div().absolute().left_0().right_0().top(px(at - 10.)).flex().justify_center().child(held)
    }

    /// The song over the whole screen.
    fn big_player(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let room = room::now();
        let (above, right, below, left) = room.covered;
        let from = self.model.read(cx).context_name().unwrap_or_default();
        let round = |id: &'static str, sign: &'static str| div().id(id).debug_selector(move || id.into()).size(px(TAP)).flex_none().flex().items_center().justify_center().rounded_full().cursor_pointer().hot(theme::haze()).child(icon(sign, 22., theme::text()));
        let head = div()
            .w_full()
            .h(px(TAP))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(round("sheet-close", "chevron-down").ml(px(-10.)).on_click(cx.listener(|this, _, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.close_side();
                    cx.notify();
                })
            })))
            .child(label(from, 14., FontWeight::SEMIBOLD, theme::soft()).min_w_0().truncate())
            .child(round("sheet-more", "dots").mr(px(-10.)).on_click(cx.listener(|this, _, _, cx| this.open_sheet(Open::More, cx))));
        let (side, bar) = (div().debug_selector(|| "sheet-side".into()).min_w_0().min_h_0().child(self.side.clone()), div().flex_none().child(self.bar.clone()));
        let body = div().size_full().pl(px(left + 20.)).pr(px(right + 20.)).pt(px(above + 4.)).pb(px(below + EDGE));
        let body = if room.lying {
            let column = div().flex_1().min_w_0().h_full().flex().flex_col().justify_between().child(head).child(bar.w_full());
            body.flex().gap(px(28.)).child(side.w(px((room.wide - left - right) * 0.42)).h_full()).child(column)
        } else {
            let lists = self.model.read(cx).side_tab != SideTab::Playing;
            body.flex().flex_col().child(head).child(side.flex_1().w_full().when(lists, |d| d.pb(px(12.)))).child(bar.w_full())
        };
        div().debug_selector(|| "sheet".into()).size_full().bg(theme::panel()).child(body)
    }

    pub(super) fn open_sheet(&mut self, what: Open, cx: &mut Context<Self>) {
        self.bar.update(cx, |bar, cx| bar.show(Some(what), cx));
        cx.notify();
    }

    /// What the back button closes, nearest first. False when nothing is left to close.
    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) -> bool {
        if self.model.read(cx).side_open {
            self.model.update(cx, |m, cx| {
                m.close_side();
                cx.notify();
            });
            return true;
        }
        if room::phone() && (self.settings.inside || self.settings.looks) && *self.model.read(cx).history.current() == Route::Settings {
            self.visit_settings(cx);
            return true;
        }
        if self.model.read(cx).history.can_back() {
            self.step(false, cx);
            return true;
        }
        false
    }
}

/// The song as a phone shows it.
struct Shown {
    title: String,
    by: String,
    cover: AnyElement,
}

impl PlayerBar {
    pub(super) fn phone(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.model.read(cx).side_open {
            return self.full(cx);
        }
        let hand = hand::now();
        match hand.song {
            Song::None => div().into_any_element(),
            Song::Row => self.small(hand.dock, cx),
            Song::Big => self.above_page(hand.cover, cx),
            Song::Block => self.in_blocks(cx),
            Song::Side => self.beside_page(cx),
        }
    }

    fn shown(&mut self, size: f32, cx: &mut Context<Self>) -> Shown {
        let m = self.model.read(cx);
        let Some(item) = m.front().cloned() else {
            let talks = m.dj_talks();
            return Shown { title: if talks { "DJ X" } else { "Nothing is playing" }.into(), by: String::new(), cover: if talks { super::dj::tile(size) } else { art(None, px(size), false) } };
        };
        let cover = self.model.update(cx, |m, _| m.cover(item.cover(if size > 64. { "large" } else { "default" })));
        Shown { title: item.name().to_owned(), by: item.artists(), cover: art(cover, px(size), false) }
    }

    /// Opens the big player.
    fn opens(id: &'static str, el: gpui::Div, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        el.id(id).debug_selector(move || id.into()).cursor_pointer().on_click(cx.listener(|this, _, _, cx| this.act(cx, |m| m.show_side(SideTab::Playing))))
    }

    fn far(&self, cx: &Context<Self>) -> f32 {
        let long = self.model.read(cx).front_long();
        if long > 0. { (self.position(cx) / long).clamp(0., 1.) as f32 } else { 0. }
    }

    /// One row, above the buttons or above the page.
    fn small(&mut self, dock: Dock, cx: &mut Context<Self>) -> AnyElement {
        let song = self.shown(SMALL_COVER, cx);
        let line = div().absolute().left(px(16.)).right(px(16.)).bottom_0().h(px(2.)).rounded_full().bg(theme::track()).child(div().h_full().w(relative(self.far(cx))).rounded_full().bg(theme::accent()));
        let radius = if dock == Dock::Blocks { 18. } else { 22. };
        let row = match dock {
            Dock::Pills => theme::docked(div(), radius),
            Dock::Blocks => theme::pane(div(), radius).bg(self.tinted(cx)),
            _ => div(),
        };
        let quiet = |el: gpui::Stateful<gpui::Div>| el.flex_none().on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation());
        Self::opens("mini", row, cx)
            .relative()
            .child(super::motion::halo("mini", theme::haze(), radius))
            .w_full()
            .h(px(MINI))
            .pl(px(8.))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(song.cover)
            .child(Self::two_lines(song.title, song.by, 15., 13.).flex_1())
            .child(quiet(Self::button_of(TAP, "play", if self.model.read(cx).heard().0 { "pause" } else { "play" }, 24., theme::accent())).on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::toggle_play))))
            .child(quiet(Self::next_of(TAP, cx)).debug_selector(|| "mini-next".into()))
            .child(line)
            .into_any_element()
    }

    fn tinted(&mut self, cx: &mut Context<Self>) -> gpui::Rgba {
        let tint = self.model.update(cx, |m, cx| {
            let url = m.front().and_then(|i| i.cover("large")).map(str::to_owned);
            m.tint(url.as_deref(), cx)
        });
        theme::mix(theme::over(theme::card(), theme::base()), tint.unwrap_or(theme::selected()), WASH)
    }

    fn two_lines(title: String, by: String, big: f32, small: f32) -> gpui::Div {
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(1.))
            .child(label(title, big, if big > 16. { FontWeight::BOLD } else { FontWeight::SEMIBOLD }, theme::text()).line_height(relative(1.2)).truncate())
            .when(!by.is_empty(), |d| d.child(label(by, small, FontWeight::NORMAL, theme::text_2()).truncate()))
    }

    fn heart(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = self.model.read(cx);
        let p = &m.playback;
        let (saved, uri) = p.saved.zip(p.uri().map(str::to_owned)).filter(|_| p.signed_in == Some(true) && !m.plays_files())?;
        let heart = Self::button_of(TAP, "like", if saved { "liked" } else { "like" }, 22., if saved { theme::accent() } else { theme::soft() });
        Some(
            heart
                .debug_selector(|| "sheet-like".into())
                .flex_none()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let uri = uri.clone();
                    this.act(cx, |m| m.set_saved(uri, !saved));
                }))
                .into_any_element(),
        )
    }

    fn dots(cx: &mut Context<Self>) -> AnyElement {
        Self::button_of(TAP, "song-more", "dots", 20., theme::soft()).debug_selector(|| "song-more".into()).flex_none().on_click(cx.listener(|this, _, _, cx| this.show(Some(Open::More), cx))).into_any_element()
    }

    /// The buttons for the song. While Spotify's DJ plays there is no shuffle, and its own button stands where repeat was.
    fn song_buttons(&self, play: f32, all: bool, cx: &mut Context<Self>) -> gpui::Div {
        let (dj, repeat, playing) = {
            let m = self.model.read(cx);
            (m.plays_dj(), m.playback.repeat, m.heard().0)
        };
        let place = |wide: f32, el: Option<AnyElement>| div().w(px(wide)).flex_none().flex().justify_center().children(el);
        let big = |id: &'static str, sign: &'static str, size: f32, ink: gpui::Rgba| Self::button_of(48., id, sign, size, ink).debug_selector(move || format!("sheet-{id}")).flex_none();
        let first = (!dj).then(|| self.shuffle_button(48., "sheet-shuffle", cx).into_any_element());
        let last = self.dj_button(TAP, "sheet-dj", cx).or_else(|| {
            let ink = if repeat == Repeat::Off { theme::soft() } else { theme::accent() };
            let again = big("repeat", if repeat == Repeat::Track { "repeat-one" } else { "repeat" }, 20., ink).on_click(cx.listener(|this, _, _, cx| {
                this.act(cx, |m| {
                    let commands = m.playback.cycle_repeat();
                    m.send(commands);
                })
            }));
            all.then(|| again.into_any_element())
        });
        let middle = div()
            .id("play")
            .debug_selector(|| "sheet-play".into())
            .size(px(play))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(theme::accent())
            .shadow(vec![theme::glow(theme::accent(), 0.25, 30.)])
            .touched(theme::accent_hi())
            .child(icon(if playing { "pause" } else { "play" }, play * 0.42, theme::on_accent()))
            .on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::toggle_play)));
        let back = big("prev", "prev", 26., theme::text()).on_click(cx.listener(|this, _, _, cx| this.act(cx, |m| m.skip_prev())));
        let on = big("next", "next", 26., theme::text()).on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::skip_next)));
        div()
            .w_full()
            .h(px(play))
            .flex()
            .items_center()
            .justify_between()
            .when(all, |d| d.child(place(48., first)))
            .child(back)
            .child(middle)
            .child(on)
            .when(all || last.is_some(), |d| d.child(place(48., last)))
    }

    fn line_and_times(&self, cx: &mut Context<Self>) -> gpui::Div {
        let (at, long) = (self.position(cx), self.model.read(cx).front_long());
        let time = |ms: f64| label(fmt_time(ms), 12., FontWeight::NORMAL, theme::soft());
        div().w_full().flex().flex_col().child(self.seek(cx)).child(div().flex().justify_between().child(time(at)).child(time(long)))
    }

    /// Stage: the song stays above every page.
    fn above_page(&mut self, cover: f32, cx: &mut Context<Self>) -> AnyElement {
        let song = self.shown(cover, cx);
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(label(song.title, 22., FontWeight::BOLD, theme::text()).line_height(relative(1.2)).line_clamp(2))
            .child(label(song.by, 14., FontWeight::NORMAL, theme::text_2()).truncate())
            .child(div().ml(px(-11.)).flex().items_center().children(self.heart(cx)).child(Self::dots(cx)).children(self.source(cx)));
        div()
            .size_full()
            .px(px(20.))
            .pt(px(16.))
            .flex()
            .flex_col()
            .child(div().h(px(cover)).flex().items_center().gap(px(16.)).child(Self::opens("song-cover", div(), cx).flex_none().child(song.cover)).child(words))
            .child(div().pt(px(8.)).child(self.seek(cx)))
            .child(self.song_buttons(60., true, cx))
            .into_any_element()
    }

    /// Tiles: the song is the first block on Home.
    fn in_blocks(&mut self, cx: &mut Context<Self>) -> AnyElement {
        const COVER: f32 = 104.;
        let song = self.shown(COVER, cx);
        let fill = self.tinted(cx);
        theme::pane(div(), theme::skin().card)
            .bg(fill)
            .size_full()
            .p(px(16.))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(Self::opens("song-cover", div(), cx).flex_none().child(song.cover))
                    .child(div().flex_1().min_w_0().flex().flex_col().child(Self::two_lines(song.title, song.by, 20., 14.)).child(div().ml(px(-11.)).flex().items_center().children(self.heart(cx)).child(Self::dots(cx)).children(self.source(cx)))),
            )
            .child(self.seek(cx))
            .child(self.song_buttons(60., true, cx))
            .into_any_element()
    }

    /// Beside the page, while the phone lies on its side.
    fn beside_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let room = room::now();
        let wide = hand::now().frame.left - room.covered.3 - 32.;
        let tall = room.tall - room.covered.0 - room.low;
        let cover = (tall - 212.).min(wide).max(64.).floor();
        let song = self.shown(cover, cx);
        div()
            .size_full()
            .px(px(16.))
            .py(px(12.))
            .flex()
            .flex_col()
            .justify_between()
            .child(Self::opens("song-cover", div(), cx).flex().justify_center().child(song.cover))
            .child(div().w_full().flex().items_center().child(Self::two_lines(song.title, song.by, 17., 13.).flex_1()).children(self.heart(cx)))
            .child(self.seek(cx))
            .child(self.song_buttons(56., wide >= 256., cx))
            .into_any_element()
    }

    /// The lower half of the big player. The cover or the next songs are above it.
    fn full(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let song = self.shown(0., cx);
        let words = div().w_full().flex().items_center().gap(px(4.)).child(Self::two_lines(song.title, song.by, 24., 15.).flex_1()).children(self.heart(cx)).children(self.source(cx));
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(if room::now().tall < 620. { 6. } else { 14. }))
            .child(words)
            .child(self.line_and_times(cx))
            .child(self.song_buttons(72., true, cx))
            .child(self.tray(cx))
            .into_any_element()
    }

    fn tray(&self, cx: &mut Context<Self>) -> gpui::Div {
        let (files, next, lyrics, elsewhere, left) = {
            let m = self.model.read(cx);
            (m.plays_files(), m.side_tab == SideTab::Queue, *m.history.current() == Route::Lyrics, m.remote.is_some(), m.sleep_left(cx.background_executor().now()))
        };
        let button = |id: &'static str, sign: &'static str, name: String, on: bool| {
            let ink = if on { theme::accent() } else { theme::soft() };
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex_1()
                .min_w_0()
                .h(px(52.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(4.))
                .rounded(px(14.))
                .cursor_pointer()
                .hot(theme::haze())
                .child(icon(sign, 20., ink))
                .child(label(name, 12., FontWeight::MEDIUM, ink).whitespace_nowrap())
        };
        let next = button("sheet-next-up", "queue", "Next up".into(), next).on_click(cx.listener(|this, _, _, cx| {
            this.act(cx, |m| m.side_tab = if m.side_tab == SideTab::Queue { SideTab::Playing } else { SideTab::Queue })
        }));
        let lyrics = button("sheet-lyrics", "lyrics", "Lyrics".into(), lyrics).on_click(cx.listener(|this, _, _, cx| {
            this.act(cx, |m| {
                m.close_side();
                if *m.history.current() != Route::Lyrics {
                    m.toggle_lyrics();
                }
            })
        }));
        let devices = (!files).then(|| {
            button("sheet-devices", "devices", "Devices".into(), elsewhere).on_click(cx.listener(|this, _, _, cx| {
                this.act(cx, |m| {
                    if !m.devices_open {
                        m.toggle_devices();
                    }
                })
            }))
        });
        let on = left.is_some();
        let sleep = button("sleep", "moon", left.unwrap_or_else(|| "Sleep".into()), on).on_click(cx.listener(|this, _, _, cx| this.show(Some(Open::Sleep), cx)));
        div().w_full().flex().child(next).child(lyrics).children(devices).child(sleep)
    }
}
