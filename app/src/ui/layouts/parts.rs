//! The parts that several layouts share: the row at the top, the buttons that lead to the places, and the cards that open over a page.
use gpui::{AnyElement, Context, FontWeight, IntoElement, MouseButton, ParentElement, Styled, Window, WindowControlArea, div, prelude::*};

use super::super::shell::{SIDE_W, Shell};
use super::super::theme;
use super::super::touch::Hot as _;
use super::super::zoom::px;
use super::super::{icon, label, motion, tip};
use super::{Frame, See};
use engine::nav::Route;

pub(crate) const TOP: f32 = 56.;
const MAC: bool = cfg!(target_os = "macos");
const FIELD_W: f32 = 440.;
const CARD_W: f32 = 320.;

/// The places that the menu of every layout leads to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Spot {
    NextUp,
    Home,
    Drift,
    Library,
    Settings,
}

impl Spot {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::NextUp => "Next up",
            Self::Home => "Home",
            Self::Drift => "Drift",
            Self::Library => "Library",
            Self::Settings => "Settings",
        }
    }

    pub(crate) fn sign(self) -> &'static str {
        match self {
            Self::NextUp => "queue",
            Self::Home => "home",
            Self::Drift => "drift",
            Self::Library => "library",
            Self::Settings => "sliders",
        }
    }

    pub(crate) fn route(self) -> Route {
        match self {
            Self::NextUp => Route::NextUp,
            Self::Home => Route::Home,
            Self::Drift => Route::Drift,
            Self::Library => Route::Library,
            Self::Settings => Route::Settings,
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::NextUp => "go-next",
            Self::Home => "go-home",
            Self::Drift => "go-drift",
            Self::Library => "go-library",
            Self::Settings => "go-settings",
        }
    }

    /// The place a page belongs to. A search belongs to none.
    pub(crate) fn of(route: &Route) -> Option<Self> {
        Some(match route {
            Route::Home => Self::Home,
            Route::Drift => Self::Drift,
            Route::NextUp => Self::NextUp,
            Route::Settings => Self::Settings,
            Route::Library | Route::Liked | Route::Files(_) | Route::Playlist(_) | Route::Album(_) | Route::Artist(_) | Route::Show(_) => Self::Library,
            Route::Search(_) | Route::Profile | Route::Lyrics => return None,
        })
    }
}

/// The page in the room that the layout leaves for it.
pub(super) fn framed(main: AnyElement, frame: &Frame) -> gpui::Div {
    div().flex_1().min_w_0().h_full().pt(px(frame.above)).pb(px(frame.below)).flex().child(main)
}

/// What the row at the top has in its middle.
pub(super) enum Middle {
    Search,
    /// The places as words. The number is how much of the row the song takes.
    Tabs(&'static [Spot], f32),
}

impl Shell {
    pub(crate) fn spot_now(&self, cx: &Context<Self>) -> Option<Spot> {
        Spot::of(self.model.read(cx).history.current())
    }

    /// While someone signs in, the menu only leads home and to the settings.
    pub(crate) fn signing_in(&self, cx: &Context<Self>) -> bool {
        self.model.read(cx).signing_in()
    }

    /// Whether the menu leads to a place now. Drift needs Spotify.
    pub(crate) fn leads_to(&self, spot: Spot, cx: &Context<Self>) -> bool {
        self.model.read(cx).leads_to(spot)
    }

    /// The bar of the player, which takes its look from the layout.
    pub(super) fn player_part(&self) -> gpui::Div {
        div().debug_selector(|| "player".into()).occlude().children(super::super::touch::steady()).child(self.bar.clone())
    }

    /// A place with its name below the sign.
    pub(super) fn tall_button(&self, spot: Spot, cx: &mut Context<Self>) -> AnyElement {
        let on = self.spot_now(cx) == Some(spot);
        let ink = if on { theme::text() } else { theme::soft() };
        div()
            .id(spot.id())
            .debug_selector(move || spot.id().into())
            .relative()
            .w(px(72.))
            .h(px(60.))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .rounded(px(14.))
            .cursor_pointer()
            .occlude()
            .when(on, |d| d.bg(theme::key()))
            .when(!on, |d| d.child(motion::halo(spot.id(), theme::haze(), 14.)))
            .child(icon(spot.sign(), 22., ink))
            .child(label(spot.name(), 12., FontWeight::SEMIBOLD, ink))
            .on_click(cx.listener(move |this, _, _, cx| this.go(spot.route(), cx)))
            .into_any_element()
    }

    /// A place with its name beside the sign.
    pub(crate) fn wide_button(&self, spot: Spot, cx: &mut Context<Self>) -> AnyElement {
        let on = self.spot_now(cx) == Some(spot);
        let ink = if on { theme::text() } else { theme::soft() };
        div()
            .id(spot.id())
            .debug_selector(move || spot.id().into())
            .relative()
            .h(px(44.))
            .w_full()
            .flex_none()
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(14.))
            .rounded(px(12.))
            .cursor_pointer()
            .occlude()
            .when(on, |d| d.bg(theme::key()))
            .when(!on, |d| d.child(motion::halo(spot.id(), theme::haze(), 12.)))
            .child(icon(spot.sign(), 20., ink))
            .child(label(spot.name(), 14., FontWeight::SEMIBOLD, ink))
            .on_click(cx.listener(move |this, _, _, cx| this.go(spot.route(), cx)))
            .into_any_element()
    }

    fn tab(&self, spot: Spot, cx: &mut Context<Self>) -> AnyElement {
        let on = self.spot_now(cx) == Some(spot);
        div()
            .id(spot.id())
            .debug_selector(move || spot.id().into())
            .h(px(44.))
            .px(px(16.))
            .flex_none()
            .flex()
            .items_center()
            .rounded(px(12.))
            .cursor_pointer()
            .occlude()
            .when(on, |d| d.bg(theme::key()))
            .when(!on, |d| d.hot(theme::haze()))
            .child(label(spot.name(), 14., FontWeight::SEMIBOLD, if on { theme::text() } else { theme::soft() }))
            .on_click(cx.listener(move |this, _, _, cx| this.go(spot.route(), cx)))
            .into_any_element()
    }

    fn logo() -> impl IntoElement {
        gpui::img("brand/logo.png").size(px(32.)).flex_none()
    }

    fn search_button(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("top-search")
            .debug_selector(|| "top-search".into())
            .relative()
            .h(px(40.))
            .w(px(FIELD_W))
            .min_w_0()
            .flex_shrink(1.)
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(20.))
            .bg(theme::haze())
            .cursor_pointer()
            .occlude()
            .child(motion::halo("top-search", theme::haze(), 20.))
            .child(icon("search", 18., theme::soft()))
            .child(div().flex_1().min_w_0().child(label("Search songs, places and settings", 14., FontWeight::NORMAL, theme::soft()).truncate()))
            .child(label(concat!(command!(), " K"), 12., FontWeight::NORMAL, theme::text_2()).flex_none())
            .on_click(cx.listener(|this, _, window, cx| this.open_quick(window, cx)))
            .into_any_element()
    }

    fn top_button(id: &'static str, sign: &'static str, words: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
        super::super::library::icon_button(id, sign).debug_selector(move || id.into()).occlude().tooltip(tip(words)).when(on, |d| d.bg(theme::key()))
    }

    pub(crate) fn mini_button(&self, cx: &mut Context<Self>) -> AnyElement {
        Self::top_button("top-overlay", "overlay", "Mini player", self.model.read(cx).prefs.overlay)
            .on_click(|_, _, cx| cx.defer(super::super::overlay::toggle))
            .into_any_element()
    }

    /// Belongs right before the buttons of the window.
    pub(crate) fn feedback_button(cx: &mut Context<Self>) -> Option<AnyElement> {
        let button = || Self::top_button("top-feedback", "feedback", "Send feedback", false).on_click(cx.listener(|this, _, window, cx| this.open_feedback(window, cx)));
        (!engine::mobile() && Self::takes_feedback()).then(|| button().into_any_element())
    }

    pub(crate) fn window_buttons(&self, window: &Window) -> Option<gpui::Div> {
        let control = |id: &'static str, name: &str, area: WindowControlArea, over: gpui::Rgba| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .relative()
                .child(motion::halo(id, over, 12.))
                .w(px(40.))
                .h(px(32.))
                .rounded(px(12.))
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .window_control_area(area)
                .child(icon(name, 16., theme::soft()))
        };
        (!MAC && !engine::mobile()).then(|| {
            let (max, size) = if window.is_maximized() { ("win-restore", "win-max") } else { ("win-max", "win-max") };
            div()
                .flex()
                .flex_none()
                .gap(px(4.))
                .child(control("win-min", "win-min", WindowControlArea::Min, theme::track()))
                .child(control(size, max, WindowControlArea::Max, theme::track()))
                .child(control("win-close", "win-close", WindowControlArea::Close, theme::danger()))
        })
    }

    /// Someone moves the window by holding an empty part of the row.
    pub(crate) fn drags(row: gpui::Div) -> gpui::Div {
        row.window_control_area(WindowControlArea::Drag).when(MAC, |d| {
            d.on_mouse_down(MouseButton::Left, |ev, window, _| {
                if ev.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            })
        })
    }

    pub(super) fn top_row(&mut self, middle: Middle, see: &See, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let row = || Self::drags(div()).absolute().top_0().h(px(TOP)).flex().items_center();
        let (update, mini) = (self.update_button(cx), (!engine::mobile()).then(|| self.mini_button(cx)));
        let ends = div().flex().flex_none().items_center().gap(px(8.)).children(update);
        let logo = div().w(px(64.)).flex_none().flex().justify_center().child(Self::logo());
        match middle {
            Middle::Search => {
                let arrows = see.menu.then(|| self.nav_arrows(cx)).flatten();
                let finds = see.menu && !self.signing_in(cx);
                let side = || div().flex_1().flex_basis(px(0.)).min_w_0().flex().items_center();
                row()
                    .left_0()
                    .right_0()
                    .pr(px(12.))
                    .child(side().child(logo).child(div().pl(px(24.)).children(arrows)))
                    .children(finds.then(|| self.search_button(cx)))
                    .child(side().justify_end().child(ends.children(mini).children(Self::feedback_button(cx)).children(self.window_buttons(window))))
                    .into_any_element()
            }
            Middle::Tabs(spots, song_w) => {
                let signing = self.signing_in(cx);
                let tabs = see.menu.then(|| {
                    let spots: Vec<Spot> = spots.iter().copied().filter(|&s| self.leads_to(s, cx)).collect();
                    div().flex().flex_none().gap(px(4.)).children(spots.into_iter().map(|s| self.tab(s, cx)).collect::<Vec<_>>())
                });
                let blocks = (see.blocks && see.menu).then(|| {
                    Self::top_button("edit-blocks", "grid", "Move the blocks", self.moving_blocks).on_click(cx.listener(|this, _, _, cx| this.move_blocks(cx)))
                });
                let find = (see.menu && !signing).then(|| Self::top_button("top-search", "search", "Search", false).on_click(cx.listener(|this, _, window, cx| this.open_quick(window, cx))));
                let ends = ends.children(blocks).children(find).children(mini).children(Self::feedback_button(cx)).children(self.window_buttons(window));
                if song_w > 0. {
                    let full = Self::top_button("song-full", "full", "Only the song", false).on_click(cx.listener(|this, _, window, cx| this.show_alone(true, false, window, cx)));
                    let song = row().left_0().w(px(song_w)).pr(px(20.)).justify_between().child(logo).child(full);
                    let page = row().left(px(song_w)).right_0().pl(px(16.)).pr(px(12.)).justify_between().children(tabs).child(ends);
                    return div().absolute().top_0().left_0().right_0().h(px(TOP)).child(song).child(page).into_any_element();
                }
                let side = || div().flex_1().flex_basis(px(0.)).min_w_0().flex().items_center();
                row().left_0().right_0().pr(px(12.)).child(side().child(logo)).children(tabs).child(side().justify_end().child(ends)).into_any_element()
            }
        }
    }

    /// The cards that open over the page, above the button that opened them: the playlists for a song on the left, the devices on the right.
    pub(super) fn cards_over(&mut self, left: gpui::Pixels, right: gpui::Pixels, low: gpui::Pixels, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let add = self.add_card(window, cx).into_any_element();
        let card = |wide: f32| div().absolute().bottom(low).w(px(wide)).flex().flex_col().occlude();
        div()
            .absolute()
            .inset_0()
            .child(card(CARD_W).left(left).child(add))
            .child(card(SIDE_W).right(right).child(self.sheet.clone()))
            .into_any_element()
    }
}
