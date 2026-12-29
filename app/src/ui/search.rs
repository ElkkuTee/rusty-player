use std::rc::Rc;
use std::time::Duration;

use gpui::{AnyElement, Context, Focusable, FontWeight, IntoElement, MouseButton, ParentElement, Styled, Window, div, prelude::*};

use super::pages::{RowKind, page, section};
use super::shell::Shell;
use super::zoom::px;
use super::{icon, label, theme};
use super::touch::Hot as _;
use engine::backend::Request;
use engine::nav::Route;
use engine::web_api::library::{Card, SearchResults};

const FIELD_W: f32 = 600.;
const FIELD_H: f32 = 60.;
const TYPING: Duration = Duration::from_millis(300);
const SIDE_BY_SIDE: f32 = 860.;
const COLUMN_GAP: f32 = 32.;

fn nothing_in(r: &SearchResults) -> bool {
    r.tracks.is_empty() && [&r.artists, &r.albums, &r.playlists, &r.shows, &r.audiobooks].iter().all(|cards| cards.is_empty())
}

fn best_cards(artists: &mut Vec<Card>, albums: &mut Vec<Card>) -> Vec<Card> {
    let first = |cards: &mut Vec<Card>, n: usize| cards.drain(..n.min(cards.len())).collect::<Vec<_>>();
    let mut best = first(artists, 3);
    let room = 9 - best.len().div_ceil(3) * 3;
    best.extend(first(albums, room));
    best
}

impl Shell {
    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() {
            return;
        }
        self.menu = None;
        if !matches!(self.model.read(cx).history.current(), Route::Search(_)) {
            self.go(Route::Search(String::new()), cx);
        }
        window.focus(&self.search.read(cx).focus_handle(cx), cx);
        self.search.update(cx, |s, cx| s.select_all(&super::text_input::SelectAll, window, cx));
        cx.notify();
    }

    /// Where a tap opens the page. The keyboard would cover half of it, so it waits for a tap on the field, or for a second one here.
    pub(super) fn visit_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = matches!(self.model.read(cx).history.current(), Route::Search(_));
        let behind = super::room::phone() && std::mem::take(&mut self.lib_open);
        if !engine::mobile() || here && !behind {
            self.open_search(window, cx);
        } else if !here {
            self.go(Route::Search(String::new()), cx);
        }
        cx.notify();
    }

    pub(super) fn on_search(&mut self, q: String, now: bool, cx: &mut Context<Self>) {
        let q = q.trim().to_owned();
        self.search_seq += 1;
        let seq = self.search_seq;
        self.main_scroll.set_offset(gpui::Point::default());
        self.model.update(cx, |m, cx| {
            m.navigate(Route::Search(q.clone()));
            if now {
                m.remember_search(&q);
            }
            cx.notify();
        });
        if q.is_empty() {
            return;
        }
        let wait = if now { Duration::ZERO } else { TYPING };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| {
                if this.search_seq == seq {
                    this.model.read(cx).request(Request::Search(q));
                }
            })
            .ok();
        })
        .detach();
    }

    fn search_field(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let focus = self.search.read(cx).focus_handle(cx);
        let (focused, typed) = (focus.is_focused(window), !self.search.read(cx).text().is_empty());
        let press = focus.clone();
        let clear = typed.then(|| {
            super::library::icon_button("search-clear", "close").bg(theme::haze()).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    window.focus(&focus, cx);
                    this.search.update(cx, |s, cx| s.clear(&super::text_input::Clear, window, cx));
                }),
            )
        });
        theme::liquid(div(), FIELD_H / 2.)
            .id("search")
            .debug_selector(|| "search".into())
            .mt(px(8.))
            .w(px(FIELD_W))
            .max_w_full()
            .h(px(FIELD_H))
            .flex_none()
            .pl(px(22.))
            .pr(px(12.))
            .flex()
            .items_center()
            .gap(px(14.))
            .cursor_text()
            .when(focused, |d| d.border_color(theme::accent().opacity(0.45)))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&press, cx))
            .child(icon("search", 22., theme::soft()))
            .child(div().flex_1().min_w_0().child(self.search.clone()))
            .children(clear)
            .into_any_element()
    }

    fn recent_searches(&self, cx: &mut Context<Self>) -> AnyElement {
        let recent = self.model.read(cx).prefs.recent_searches.clone();
        let pills = recent.into_iter().enumerate().map(|(i, q)| {
            let (again, gone) = (q.clone(), q.clone());
            div()
                .id(("search-recent", i))
                .relative()
                .h(px(40.))
                .pl(px(18.))
                .pr(px(if engine::mobile() { 4. } else { 8. }))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(20.))
                .bg(theme::haze())
                .shadow(vec![theme::rim(0.12)])
                .cursor_pointer()
                .child(super::motion::halo(("search-recent", i), theme::haze(), 20.))
                .child(label(q, 14., FontWeight::SEMIBOLD, theme::soft()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.search.update(cx, |s, cx| s.set_text(&again, cx));
                    this.on_search(again.clone(), true, cx);
                }))
                .child(
                    div()
                        .id(("search-forget", i))
                        .size(px(if engine::mobile() { 32. } else { 24. }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .hot(theme::track())
                        .child(icon("close", 12., theme::text_2()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.model.update(cx, |m, cx| {
                                m.forget_search(&gone);
                                cx.notify();
                            });
                        })),
                )
        });
        div().max_w(px(FIELD_W + 120.)).pt(px(4.)).flex().flex_wrap().justify_center().gap(px(10.)).children(pills).into_any_element()
    }

    fn findings(&mut self, mut r: SearchResults, cx: &mut Context<Self>) -> gpui::Div {
        let room = self.main_w - 2. * super::room::page_x();
        let split = room >= SIDE_BY_SIDE && !r.tracks.is_empty();
        let songs_w = if split { ((room - COLUMN_GAP) * 7. / 12.).floor() } else { room };
        let cards_w = if split { room - COLUMN_GAP - songs_w } else { room };
        let cards = best_cards(&mut r.artists, &mut r.albums);
        let rows: Vec<_> =
            r.tracks.iter().enumerate().map(|(i, t)| self.track_row(("s-track", i), RowKind::Plain, t, None, Rc::new(vec![t.uri.clone()]), cx)).collect();
        let songs = (!rows.is_empty()).then(|| div().w(px(songs_w)).flex_none().flex().flex_col().gap(px(10.)).child(section("Songs").pl(px(12.))).child(div().flex().flex_col().children(rows)));
        let near = (!cards.is_empty()).then(|| {
            let grid = self.card_grid("s-near", cards, cards_w, cx);
            div().w(px(cards_w)).flex_none().flex().flex_col().gap(px(16.)).child(section("Artists and albums")).child(grid)
        });
        let top = div().w_full().flex().gap(px(if split { COLUMN_GAP } else { 16. })).when(!split, |d| d.flex_col()).children(songs).children(near);
        let mut body = div().debug_selector(|| "findings".into()).w_full().pt(px(12.)).flex().flex_col().gap(px(16.)).child(top);
        for (prefix, title, cards) in [
            ("s-pl", "Playlists", r.playlists),
            ("s-artist", "More artists", r.artists),
            ("s-album", "More albums", r.albums),
            ("s-show", "Podcasts", r.shows),
            ("s-book", "Audiobooks", r.audiobooks),
        ] {
            if !cards.is_empty() {
                body = body.child(section(title)).child(self.card_grid(prefix, cards, room, cx));
            }
        }
        body
    }

    /// The person's own files that match, above what Spotify finds.
    fn own_findings(&mut self, q: &str, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let tracks = self.model.read(cx).found_files(q);
        if tracks.is_empty() {
            let alone = !self.model.read(cx).signed_in();
            return alone.then(|| label(format!("Nothing in Your files for \u{201c}{q}\u{201d}."), 15., FontWeight::NORMAL, theme::soft()).pt(px(16.)));
        }
        let uris = Rc::new(tracks.iter().map(|t| t.uri.clone()).collect::<Vec<_>>());
        let rows: Vec<_> = tracks.iter().enumerate().map(|(i, t)| self.track_row(("s-file", i), RowKind::Plain, t, None, uris.clone(), cx)).collect();
        Some(div().w_full().pt(px(12.)).flex().flex_col().gap(px(10.)).child(section("Your files").pl(px(12.))).child(div().flex().flex_col().children(rows)))
    }

    pub(super) fn search_page(&mut self, q: &str, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let body = page().items_center().child(self.search_field(window, cx));
        if q.is_empty() {
            return body.child(self.recent_searches(cx)).into_any_element();
        }
        let own = self.own_findings(q, cx);
        let body = body.children(own);
        if !self.model.read(cx).signed_in() {
            return body.into_any_element();
        }
        let Some((shown, found)) = self.model.read(cx).search.clone() else { return body.into_any_element() };
        if shown == q && nothing_in(&found) {
            let text = format!("Nothing found for \u{201c}{q}\u{201d}. Check the spelling or try fewer words.");
            return body.child(label(text, 15., FontWeight::NORMAL, theme::soft()).pt(px(16.))).into_any_element();
        }
        body.child(self.findings(found, cx).when(shown != q, |d| d.opacity(0.6))).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_cards_fill_three_rows_and_the_rest_stay_for_later() {
        let cards = |n: usize| (0..n).map(|i| Card { uri: i.to_string(), ..Default::default() }).collect::<Vec<_>>();
        let split = |artists, albums| {
            let (mut artists, mut albums) = (cards(artists), cards(albums));
            (best_cards(&mut artists, &mut albums).len(), artists.len(), albums.len())
        };
        assert_eq!(split(10, 10), (9, 7, 4));
        assert_eq!(split(0, 10), (9, 0, 1));
        assert_eq!(split(1, 1), (2, 0, 0));
        assert_eq!(split(0, 0), (0, 0, 0));
    }

    #[test]
    fn only_a_wholly_empty_answer_counts_as_nothing() {
        assert!(nothing_in(&SearchResults::default()));
        assert!(!nothing_in(&SearchResults { shows: vec![Card::default()], ..Default::default() }));
    }
}
