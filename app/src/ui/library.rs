use std::sync::Arc;

use gpui::{
    AnimationExt, AnyElement, Context, ElementId, Focusable, FontWeight, Image, IntoElement, MouseButton, ParentElement, SharedString, Styled, Window,
    div, prelude::*,
};

use super::menu::Target;
use super::shell::{LIB_W, LibFilter, LibSort, RAIL_W, Shell};
use super::{art, icon, label, theme};
use super::zoom::{px, unpx};
use super::touch::Hot as _;
use engine::nav::Route;
use engine::web_api::library::Card;

pub(super) fn row(
    id: impl Into<ElementId>,
    selected: bool,
    cover: AnyElement,
    name: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    named_row(id, selected, cover, name, theme::text(), subtitle)
}

fn named_row(
    id: impl Into<ElementId>,
    selected: bool,
    cover: AnyElement,
    name: impl Into<SharedString>,
    ink: gpui::Rgba,
    subtitle: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    let (id, subtitle): (ElementId, SharedString) = (id.into(), subtitle.into());
    div()
        .id(id.clone())
        .relative()
        .flex()
        .items_center()
        .gap(px(12.))
        .p(px(8.))
        .rounded(px(14.))
        .cursor_pointer()
        .when(selected, |d| d.bg(theme::track()))
        .when(!selected, |d| d.child(super::motion::halo(id, theme::haze(), 14.)))
        .child(cover)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w_0()
                .child(label(name.into(), 14., FontWeight::SEMIBOLD, ink).truncate())
                .when(!subtitle.is_empty(), |d| d.child(label(subtitle, 12., FontWeight::NORMAL, theme::text_2()))),
        )
}

pub(super) fn lib_view(list: Vec<Card>, sort: LibSort, query: &str, pins: &[String]) -> Vec<Card> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<Card> = list
        .into_iter()
        .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q) || c.subtitle.to_lowercase().contains(&q))
        .collect();
    match sort {
        LibSort::Recents => {}
        LibSort::Alphabetical => out.sort_by_key(|c| c.name.to_lowercase()),
        LibSort::Creator => out.sort_by_key(|c| (c.subtitle.to_lowercase(), c.name.to_lowercase())),
    }
    out.sort_by_key(|c| !pins.contains(&c.uri));
    out
}

fn row_spans(rows: &[gpui::Bounds<gpui::Pixels>]) -> Vec<(gpui::Pixels, gpui::Pixels)> {
    rows.iter().map(|b| (b.top() - rows[0].top(), b.size.height)).collect()
}

/// The sign of Liked Songs, in the place where a list has its cover.
pub(super) fn liked_tile(size: f32) -> AnyElement {
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(theme::corner(size)))
        .bg(theme::liked_cover())
        .flex()
        .items_center()
        .justify_center()
        .child(icon("heart-fill", size * 0.42, theme::bright()))
        .into_any_element()
}

impl Shell {
    /// Tiles on a phone begins as a grid, the other layouts as a list. The button changes both.
    pub(super) fn lists_in_grid(&self, cx: &gpui::App) -> bool {
        let tiles = super::room::phone() && super::layouts::kind() == super::layouts::Kind::Tiles;
        self.model.read(cx).prefs.lib_grid != tiles
    }

    pub(super) fn library_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let current = self.model.read(cx).history.current().clone();
        let filter = self.lib_filter;
        let (sort, query) = (self.lib_sort, self.lib_search.read(cx).text().to_owned());
        let rows: Vec<_> = self.model.update(cx, |m, _| {
            let Some(lib) = m.library.clone() else { return Vec::new() };
            let list = match filter {
                LibFilter::Playlists => lib.playlists,
                LibFilter::Albums => lib.albums,
                LibFilter::Artists => lib.artists,
                LibFilter::Podcasts => lib.shows,
                LibFilter::Audiobooks => lib.audiobooks,
            };
            lib_view(list, sort, &query, &m.prefs.pins)
                .into_iter()
                .map(|c| {
                    let route = Route::from_uri(&c.uri);
                    let cover = m.cover(c.thumb.as_deref());
                    let pinned = m.prefs.pinned(&c.uri);
                    (route, c, cover, pinned)
                })
                .collect()
        });
        let signed_in = self.model.read(cx).signed_in();
        let tiles = super::room::phone() && super::layouts::kind() == super::layouts::Kind::Tiles;
        let grid = self.lists_in_grid(cx);
        let across = if tiles { 2. } else { 3. };
        let cell = if super::room::phone() { ((self.main_w - 2. * super::room::page_x() - 4. * (across - 1.)) / across).floor() } else { 90. };
        // In most layouts this is a page of its own.
        let page = current == Route::Library;
        let title = if page { self.hello("Library") } else { label("Library", 20., FontWeight::BOLD, theme::text()) };

        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(40.))
            .when(!page, |d| d.pl(px(8.)))
            .child(title)
            .child(div().flex_1())
            .when(signed_in, |d| {
                d.child(
                    div()
                        .id("lib-create")
                        .h(px(32.))
                        .px(px(12.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.))
                        .rounded_full()
                        .relative()
                        .bg(theme::haze())
                        .child(super::motion::halo("lib-create", theme::haze(), 16.))
                        .cursor_pointer()
                        .child(icon("plus", 16., theme::text()))
                        .child(label("Create", 14., FontWeight::BOLD, theme::text()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.model.update(cx, |m, cx| {
                                m.create_playlist(Vec::new());
                                cx.notify();
                            });
                        })),
                )
            });
        let chips = self.filter_chips(cx);
        let liked = signed_in.then(|| {
            row("lib-liked", false, liked_tile(48.), "Liked Songs", "Playlist")
                .on_click(cx.listener(|this, _, _, cx| this.go(Route::Liked, cx)))
        });

        let files = row("lib-files", false, super::files::tile(48.), "Your files", engine::files::count(self.model.read(cx).files.list.len()))
            .on_click(cx.listener(|this, _, _, cx| this.open_files(cx)));

        self.lib_gone.take_done();
        let dj = self.dj_row(48., cx);
        let offset = usize::from(liked.is_some()) + usize::from(dj.is_some()) + 1;
        let picked = if current == Route::Liked && liked.is_some() {
            Some(0)
        } else if matches!(current, Route::Files(_)) {
            Some(offset - 1)
        } else {
            rows.iter().position(|(r, ..)| r.as_ref() == Some(&current)).map(|i| self.lib_gone.slot(i) + offset)
        };
        if grid {
            self.lib_rows.borrow_mut().clear();
            self.lib_gone.clear();
        }
        let span = picked.and_then(|at| self.lib_rows.borrow().get(at).copied());
        let glider = span.map(|(top, height)| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .h(height)
                .rounded(px(14.))
                .bg(theme::track())
                .with_spring("lib-glide", gpui::SpringAnimation::new(PANEL_SPRING).to(top), |el, y| el.top(y))
        });
        let (spans, first_row) = (self.lib_rows.clone(), usize::from(glider.is_some()));
        let mut items: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(i, (route, c, cover, pinned))| {
                let selected = route.as_ref().is_some_and(|r| *r == current);
                let menu_card = c.clone();
                let uri = c.uri.clone();
                if !grid && self.confirm_row.as_deref() == Some(c.uri.as_str()) {
                    let el = self.confirm_delete(i, c, cover, cx);
                    return super::menu::reveal(el, ("lib-del", i), 0.).into_any_element();
                }
                let el = if grid {
                    div()
                        .id(("lib", i))
                        .w(px(cell))
                        .p(px(4.))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .rounded(px(10.))
                        .cursor_pointer()
                        .when(selected, |d| d.bg(theme::selected()))
                        .when(!selected, |d| d.hot(theme::raised()))
                        .child(self.hero(c.uri.clone(), super::hero::Rank::Row, cover, cell - 8., c.round))
                        .child(label(c.name, 12., FontWeight::SEMIBOLD, theme::text()))
                } else {
                    row(("lib", i), false, self.hero(c.uri.clone(), super::hero::Rank::Row, cover, 48., c.round), c.name, c.subtitle)
                        .when(pinned, |d| d.child(div().ml_auto().flex_none().child(icon("pin", 14., theme::accent()))))
                };
                el
                    .on_click(cx.listener(move |this, _, _, cx| match &route {
                        Some(r) => this.go(r.clone(), cx),
                        None => this.play(Some(uri.clone()), Vec::new(), String::new(), cx),
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                            this.open_menu(e.position, Target::Card(menu_card.clone()), cx)
                        }),
                    )
                    .into_any_element()
            })
            .collect();
        for (slot, (c, cover)) in self.lib_gone.iter().map(|l| (l.at, l.item.clone())).collect::<Vec<_>>() {
            let row = self.confirm_delete(usize::MAX - slot, c, cover, cx);
            if let Some(l) = self.lib_gone.at(slot) {
                items.insert(slot.min(items.len()), l.fold(row, px(2.)).into_any_element());
            }
            window.request_animation_frame();
        }
        // The places that are always there come first in the grid too.
        let own = |id: &'static str, face: AnyElement, name: &'static str| {
            div().id(id).w(px(cell)).p(px(4.)).flex().flex_col().gap(px(6.)).rounded(px(10.)).cursor_pointer().hot(theme::raised()).child(face).child(label(name, 12., FontWeight::SEMIBOLD, theme::text()))
        };
        let fixed: Vec<AnyElement> = if grid {
            let size = cell - 8.;
            let liked = signed_in.then(|| own("grid-liked", liked_tile(size), "Liked Songs").on_click(cx.listener(|this, _, _, cx| this.go(Route::Liked, cx))));
            let dj = (signed_in && self.model.read(cx).prefs.dj_x).then(|| {
                own("grid-dj", super::dj::tile(size), "DJ X").on_click(cx.listener(|this, _, _, cx| {
                    this.model.update(cx, |m, cx| {
                        m.play_dj();
                        m.tell_if_waiting(cx);
                        cx.notify();
                    })
                }))
            });
            let files = own("grid-files", super::files::tile(size), "Your files").on_click(cx.listener(|this, _, _, cx| this.open_files(cx)));
            [liked, dj, Some(files)].into_iter().flatten().map(IntoElement::into_any_element).collect()
        } else {
            Vec::new()
        };
        let list = div()
            .when(!grid, |d| {
                d.on_children_prepainted(move |children, window, _| {
                    let now = row_spans(&children[first_row..]);
                    if *spans.borrow() != now {
                        *spans.borrow_mut() = now;
                        window.request_animation_frame();
                    }
                })
            })
            .id("lib-list")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(super::touch::rides("lib-list"))
            .when(page, |d| d.pb(px(super::room::floor() + 20.)))
            .children(glider)
            .flex()
            .when(grid, |d| d.flex_wrap().gap(px(4.)).content_start())
            .when(!grid, |d| d.flex_col().gap(px(2.)))
            .when(!grid, |d| d.children(liked).children(dj).child(files))
            .children(fixed)
            .children(items);

        let search_focus = self.lib_search.read(cx).focus_handle(cx);
        let focused = search_focus.is_focused(window);
        let open = focused || !query.is_empty();
        let high = if super::room::phone() { 40. } else { 32. };
        let tools = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(
                div()
                    .id("lib-search")
                    .when(open, |d| d.flex_1().min_w_0().px(px(10.)).bg(theme::raised()))
                    .when(!open, |d| d.w(px(high)).justify_center().hover(|s| s.bg(theme::raised())))
                    .h(px(high))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .overflow_hidden()
                    .rounded_full()
                    .cursor_pointer()
                    .when(focused, |d| d.border_1().border_color(theme::text()))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&search_focus, cx))
                    .child(icon("search", 16., theme::text_2()))
                    .when(open, |d| d.child(div().flex_1().min_w_0().child(self.lib_search.clone()))),
            )
            .when(!open, |d| d.child(div().flex_1()))
            .child(
                div()
                    .id("lib-sort")
                    .h(px(high))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .cursor_pointer()
                    .hot(theme::raised())
                    .text_size(super::zoom::letters(13.))
                    .text_color(theme::text_2())
                    .child(sort.name())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.lib_sort = this.lib_sort.next();
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("lib-layout")
                    .size(px(high))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .hot(theme::raised())
                    .child(icon(if grid { "list" } else { "grid" }, 16., theme::text_2()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.model.update(cx, |m, cx| {
                            m.prefs.lib_grid = !m.prefs.lib_grid;
                            m.prefs.save();
                            cx.notify();
                        });
                    })),
            );

        let body = div()
            .map(|d| if page { d.w_full().px(px(super::room::page_x())).pt(px(super::room::top())) } else { d.w(px(LIB_W - 2.)).p(px(12.)) })
            .debug_selector(|| "lib-body".into())
            .h_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(header)
            .when(signed_in, |d| d.child(chips).child(tools))
            .child(div().relative().flex_1().min_h_0().flex().flex_col().child(super::menu::reveal(list, ("lib-view", grid as usize), 0.)));
        super::menu::slide(body, "lib-in", -16., 0.).into_any_element()
    }

    /// Spotify's own DJ, right below Liked Songs.
    fn dj_row(&self, size: f32, cx: &mut Context<Self>) -> Option<gpui::Stateful<gpui::Div>> {
        let m = self.model.read(cx);
        (m.prefs.dj_x && m.signed_in()).then(|| {
            let (on, words) = (m.plays_dj(), if size > 40. { "Made by Spotify" } else { "" });
            named_row("lib-dj", false, super::dj::tile(size), "DJ X", if on { theme::accent() } else { theme::text() }, words)
                .debug_selector(|| "lib-dj".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.model.update(cx, |m, cx| {
                        m.play_dj();
                        m.tell_if_waiting(cx);
                        cx.notify();
                    })
                }))
        })
    }

    /// The menu of the Library layout: the places, and every playlist below them.
    pub(super) fn list_column(&mut self, cx: &mut Context<Self>) -> AnyElement {
        const SIZE: f32 = 36.;
        let current = self.model.read(cx).history.current().clone();
        let signed_in = self.model.read(cx).signed_in();
        let lists: Vec<_> = self.model.update(cx, |m, _| {
            let Some(lib) = m.library.clone() else { return Vec::new() };
            let all = lib.playlists.into_iter().chain(lib.albums).collect();
            lib_view(all, LibSort::Recents, "", &m.prefs.pins).into_iter().map(|c| (Route::from_uri(&c.uri), m.cover(c.thumb.as_deref()), c)).collect()
        });
        let liked = signed_in.then(|| {
            row("lib-liked", current == Route::Liked, liked_tile(SIZE), "Liked Songs", "").on_click(cx.listener(|this, _, _, cx| this.go(Route::Liked, cx)))
        });
        let dj = self.dj_row(SIZE, cx);
        let files = row("lib-files", matches!(current, Route::Files(_)), super::files::tile(SIZE), "Your files", "").on_click(cx.listener(|this, _, _, cx| this.open_files(cx)));
        let playing = self.model.read(cx).playback.context.as_ref().map(|c| c.uri.clone());
        let rows = lists.into_iter().enumerate().map(|(i, (route, cover, card))| {
            let on = route.as_ref() == Some(&current);
            let cover = match route.as_ref().and_then(super::hero::key_of) {
                Some(key) => self.hero(key, super::hero::Rank::Rail, cover, SIZE, card.round),
                None => art(cover, px(SIZE), card.round),
            };
            let ink = if playing.as_ref() == Some(&card.uri) { theme::accent() } else { theme::text() };
            let menu_card = card.clone();
            named_row(("lib", i), on, cover, card.name, ink, "")
                .on_click(cx.listener(move |this, _, _, cx| match &route {
                    Some(r) => this.go(r.clone(), cx),
                    None => this.play(Some(card.uri.clone()), Vec::new(), String::new(), cx),
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| this.open_menu(e.position, Target::Card(menu_card.clone()), cx)))
        });
        let rows: Vec<_> = rows.collect();
        let whole = div()
            .id("lib-all")
            .debug_selector(|| "lib-all".into())
            .flex_none()
            .mt(px(10.))
            .h(px(36.))
            .px(px(12.))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(10.))
            .cursor_pointer()
            .hot(theme::haze())
            .tooltip(super::tip("Filter and sort"))
            .child(label("Your library", 14., FontWeight::NORMAL, theme::soft()))
            .child(icon("forward", 14., theme::soft()))
            .on_click(cx.listener(|this, _, _, cx| this.go(Route::Library, cx)));
        let list = div().id("lib-side").flex_1().min_h_0().overflow_y_scroll().children(super::touch::rides("lib-side")).flex().flex_col().children(liked).children(dj).child(files).children(rows);
        use super::layouts::parts::Spot;
        let signing = self.signing_in(cx);
        div()
            .size_full()
            .pl(px(12.))
            .pr(px(8.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .occlude()
            .child(self.wide_button(Spot::Home, cx))
            .when(self.leads_to(Spot::Drift, cx), |d| d.child(self.wide_button(Spot::Drift, cx)))
            .when(signed_in && !signing, |d| d.child(whole))
            .child(if signing { div().flex_1().into_any_element() } else { list.into_any_element() })
            .child(self.wide_button(Spot::Settings, cx))
            .into_any_element()
    }

    fn confirm_delete(&mut self, i: usize, c: Card, cover: Option<Arc<Image>>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let gone = (c.clone(), cover.clone());
        div()
            .id(("lib", i))
            .flex()
            .items_center()
            .gap(px(10.))
            .p(px(8.))
            .rounded(px(12.))
            .bg(theme::danger().opacity(0.18))
            .border_1()
            .border_color(theme::danger().opacity(0.53))
            .child(art(cover, px(48.), c.round))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(label(format!("Delete {}?", c.name), 14., FontWeight::SEMIBOLD, theme::text()))
                    .child(label("It leaves your library", 12., FontWeight::NORMAL, theme::text_2())),
            )
            .child(super::dialog::button("lib-del-keep", "Keep", false).h(px(32.)).px(px(12.)).text_size(super::zoom::letters(13.)).on_click(
                cx.listener(|this, _, _, cx| {
                    this.confirm_row = None;
                    cx.notify();
                }),
            ))
            .child(
                super::dialog::button("lib-del-go", "Delete", true)
                    .h(px(32.))
                    .px(px(12.))
                    .text_size(super::zoom::letters(13.))
                    .bg(theme::danger())
                    .text_color(theme::bright())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.confirm_row = None;
                        this.leave_library(i, gone.clone());
                        this.model.update(cx, |m, cx| {
                            m.delete_playlist(&gone.0.uri);
                            cx.notify();
                        });
                    })),
            )
    }

    fn leave_library(&mut self, row: usize, gone: (Card, Option<Arc<Image>>)) {
        let slot = self.lib_gone.slot(row);
        if let Some(&(_, height)) = self.lib_rows.borrow().get(slot + 1) {
            self.lib_gone.add(slot, gone, height);
        }
    }

    fn filter_chips(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.lib_filter;
        div()
            .id("lib-chips")
            .flex()
            .flex_none()
            .gap(px(8.))
            .overflow_x_scroll()
            .children(super::touch::rides("lib-chips"))
            .children(LibFilter::ALL.into_iter().map(|f| {
                let on = f == current;
                div()
                    .id(f.name())
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .rounded_full()
                    .cursor_pointer()
                    .bg(if on { theme::accent() } else { theme::haze() })
                    .when(!on, |d| d.hot(theme::track()))
                    .child(label(f.name(), 13., FontWeight::NORMAL, if on { theme::on_accent() } else { theme::text() }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.lib_filter = f;
                        cx.notify();
                    }))
            }))
            .into_any_element()
    }

    pub(super) fn rail(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.model.read(cx).history.current().clone();
        let signed_in = self.model.read(cx).signed_in();
        let lists: Vec<_> = self.model.update(cx, |m, _| {
            let Some(lib) = m.library.clone() else { return Vec::new() };
            lib_view(lib.playlists, LibSort::Recents, "", &m.prefs.pins)
                .into_iter()
                .filter_map(|c| Some((Route::from_uri(&c.uri)?, m.cover(c.thumb.as_deref()), c)))
                .collect()
        });
        let place = |id: &'static str, name: &'static str, tip: &'static str, on: bool| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .relative()
                .size(px(48.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .tooltip(super::tip(tip))
                .when(on, |d| d.bg(theme::accent()).shadow(vec![theme::glow(theme::accent(), 0.28, 22.)]))
                .when(!on, |d| d.child(super::motion::halo(id, theme::haze(), 24.)))
                .child(icon(name, 22., if on { theme::on_accent() } else { theme::soft() }))
        };
        let signing = self.signing_in(cx);
        let line = || div().w(px(28.)).h(px(1.)).my(px(6.)).flex_none().bg(theme::track());
        let home = place("rail-home", "home", "Home", current == Route::Home).on_click(cx.listener(|this, _, _, cx| this.go(Route::Home, cx)));
        let drift = place("rail-drift", "drift", "Drift", current == Route::Drift).on_click(cx.listener(|this, _, _, cx| this.go(Route::Drift, cx)));
        let search = place("rail-search", "search", "Search", matches!(current, Route::Search(_)))
            .on_click(cx.listener(|this, _, window, cx| this.visit_search(window, cx)));
        let library = place("rail-library", "library", "Library", false)
            .when(self.lib_open, |d| d.bg(theme::key()).shadow(vec![theme::rim(0.2)]))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_library(cx)));
        let settings = place("rail-settings", "sliders", "Settings", current == Route::Settings).on_click(cx.listener(|this, _, _, cx| this.go(Route::Settings, cx)));
        let covers = div()
            .id("rail-lists")
            .w_full()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .overflow_y_scroll()
            .children(super::touch::rides("lib-rail"))
            .children(lists.into_iter().enumerate().map(|(i, (route, cover, card))| {
                let on = route == current;
                let radius = if card.round { 22. } else { theme::corner(44.) };
                let menu_card = card.clone();
                let el = div()
                    .id(("rail", i))
                    .p(px(2.))
                    .rounded(px(radius + 4.))
                    .border_2()
                    .border_color(if on { theme::accent() } else { theme::accent().opacity(0.) })
                    .cursor_pointer()
                    .tooltip(super::tip(card.name.clone()))
                    .child(match super::hero::key_of(&route) {
                        Some(key) => self.hero(key, super::hero::Rank::Rail, cover, 44., card.round),
                        None => art(cover, px(44.), card.round),
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.go(route.clone(), cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| this.open_menu(e.position, Target::Card(menu_card.clone()), cx)));
                super::menu::stagger(el, ("rail-st", i), i)
            }));
        let profile = self.profile_button(cx);
        theme::liquid(div(), RAIL_W / 2.)
            .debug_selector(|| "rail".into())
            .w(px(RAIL_W))
            .h_full()
            .pt(px(if cfg!(target_os = "macos") { 40. } else { 16. }))
            .pb(px(12.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .child(div().flex_none().pb(px(8.)).child(icon("moon", 26., theme::accent())))
            .child(home)
            .when(!signing, |d| d.child(search))
            .when(signed_in && !signing, |d| d.child(drift).child(library).child(line()).child(covers))
            .when(!signed_in || signing, |d| d.child(div().flex_1()))
            .child(settings)
            .children(profile)
    }
}

pub(super) fn rims(r: f32, x: f32, y: f32, fill: gpui::Rgba) -> impl IntoElement {
    div().absolute().left_0().right_0().top(px(y)).bottom(px(y)).child(
        gpui::canvas(|_, _, _| (), move |b, _, window, _| {
            let (w, h) = (unpx(b.size.width), unpx(b.size.height));
            for (cx, dx) in [(x, 1.), (w - x, -1.)] {
                for (cy, dy) in [(0., 1.), (h, -1.)] {
                    let at = |u: f32, v: f32| gpui::point(b.origin.x + px(cx + u * dx), b.origin.y + px(cy + v * dy));
                    let mut p = gpui::PathBuilder::fill();
                    p.move_to(at(0., 0.));
                    p.line_to(at(r, 0.));
                    p.arc_to(gpui::point(px(r), px(r)), px(0.), false, (dx > 0.) != (dy > 0.), at(0., r));
                    p.close();
                    if let Ok(path) = p.build() {
                        window.paint_path(path, fill);
                    }
                }
            }
        })
        .size_full(),
    )
}

pub(super) fn dropping(
    id: &'static str,
    open: bool,
    full: f32,
    list: gpui::Div,
    on_out: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let list = list
        .overflow_hidden()
        .rounded(px(18.))
        .bg(theme::raised())
        .border_1()
        .border_color(theme::track())
        .shadow(vec![theme::drop_shadow(0.45, 16., 44.)]);
    let list = if open { list.occlude().on_mouse_down_out(on_out) } else { list };
    let list = list.with_spring(id, gpui::SpringAnimation::new(PANEL_SPRING).to(px(if open { full } else { 0. })), move |el, h| {
        let h = unpx(h).max(0.);
        el.h(px(h)).opacity((h / full * 1.5).min(1.)).when(h < 1. && !open, |el| el.invisible())
    });
    gpui::deferred(gpui::anchored().snap_to_window().child(list)).with_priority(1)
}

pub(super) const PANEL_SPRING: gpui::SpringConfig = gpui::SpringConfig::new(273.0, 28.4, 1.0);

pub(super) fn rising(id: &'static str, open: bool, full: f32, body: gpui::Div) -> impl IntoElement {
    let gap = super::shell::GAP;
    let target = px(if open { full } else { 0. });
    div()
        .flex_none()
        .w_0()
        .min_w_full()
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(body.mt(px(gap)).flex_1().min_h(px(full)).rounded(px(theme::skin().card)).border_1().border_color(theme::track()))
        .with_spring(id, gpui::SpringAnimation::new(PANEL_SPRING).to(target), move |el, h| {
            let h = unpx(h).max(0.);
            el.h(px(h + h.min(gap)))
        })
}

const LEAVES: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Default)]
pub(super) struct Linger(Option<std::time::Instant>);

impl Linger {
    pub fn shows(&mut self, open: bool) -> bool {
        if open {
            self.0 = Some(std::time::Instant::now());
        }
        open || self.0.is_some_and(|t| t.elapsed() < LEAVES)
    }
}

pub(super) fn drawer(id: &'static str, open: bool, width: f32, body: Option<AnyElement>) -> impl IntoElement {
    let card = theme::liquid(div(), theme::skin().panel).debug_selector(|| id.into()).relative().h_full().overflow_hidden().children(body);
    let to = px(if open { width } else { 0. });
    div().h_full().flex_none().with_spring(id, gpui::SpringAnimation::new(PANEL_SPRING).to(to), move |el, w| {
        let w = unpx(w).max(0.);
        el.w(px(w + super::shell::EDGE.min(w))).opacity((w / width * 3.).min(1.)).child(card.w(px(w)))
    })
}

pub(super) fn icon_button(id: &'static str, name: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(36.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .relative()
        .rounded_full()
        .cursor_pointer()
        .child(super::motion::halo(id, theme::haze(), 18.))
        .child(icon(name, 18., theme::text_2()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(name: &str, subtitle: &str) -> Card {
        Card { name: name.into(), subtitle: subtitle.into(), ..Default::default() }
    }

    #[test]
    fn highlight_follows_rows_below_a_wrapped_name() {
        let row = |y: f32, h: f32| gpui::Bounds::new(gpui::point(px(8.), px(y)), gpui::size(px(284.), px(h)));
        let spans = row_spans(&[row(100., 64.), row(166., 87.), row(255., 64.)]);
        assert_eq!(spans, [(px(0.), px(64.)), (px(66.), px(87.)), (px(155.), px(64.))]);
        assert!(row_spans(&[]).is_empty());
    }

    #[test]
    fn lib_view_filters_and_sorts() {
        let list = vec![card("beta", "Playlist · zed"), card("Alpha", "Playlist · amy"), card("gamma", "Playlist · amy")];
        let names = |v: Vec<Card>| v.into_iter().map(|c| c.name).collect::<Vec<_>>();
        assert_eq!(names(lib_view(list.clone(), LibSort::Recents, "", &[])), ["beta", "Alpha", "gamma"]);
        assert_eq!(names(lib_view(list.clone(), LibSort::Alphabetical, "", &[])), ["Alpha", "beta", "gamma"]);
        assert_eq!(names(lib_view(list.clone(), LibSort::Creator, "", &[])), ["Alpha", "gamma", "beta"]);
        assert_eq!(names(lib_view(list.clone(), LibSort::Recents, " AMY ", &[])), ["Alpha", "gamma"]);
        let mut pinned = list;
        pinned[2].uri = "spotify:playlist:g".into();
        assert_eq!(
            names(lib_view(pinned, LibSort::Alphabetical, "", &["spotify:playlist:g".into()])),
            ["gamma", "Alpha", "beta"]
        );
    }
}
