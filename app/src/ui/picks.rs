use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gpui::{AnyElement, Context, FontWeight, IntoElement, Modifiers, ParentElement, Point, Pixels, Styled, div, prelude::*};

use super::dialog::Dialog;
use super::menu::Target;
use super::shell::Shell;
use super::zoom::px;
use super::{Model, icon, label, theme};
use super::touch::Hot as _;
use engine::backend::Request;
use engine::nav::Route;
use engine::picks::{doubles, removal};
use engine::queue::Held;
use engine::web_api::library::{PageData, Track};

const FOLDS: usize = 8;
const NAMED: f32 = 720.;

type Rows = Rc<Vec<Vec<usize>>>;

#[derive(Default)]
pub(super) struct Picks {
    pub(super) rows: BTreeMap<usize, String>,
    anchor: Option<usize>,
    pub(super) doubles: bool,
    found: Option<((String, usize, String, String), Rows)>,
}

fn songs(n: usize) -> String {
    if n == 1 { "1 song".to_owned() } else { format!("{n} songs") }
}

impl Model {
    pub(super) fn queue_all(&mut self, tracks: &[Track], next: bool, cx: &mut Context<Self>) {
        let held: Vec<Held> = tracks.iter().map(Held::from).collect();
        let what = if let [one] = held.as_slice() { one.name.clone() } else { songs(held.len()) };
        if self.jam_live() {
            held.into_iter().for_each(|h| self.queue_add(h));
        } else {
            self.held.put(held, next);
            self.feed_queue();
        }
        let place = if next { "next in the queue" } else { "added to the queue" };
        self.show_notice(format!("{what} {place}"), cx);
    }

    pub(super) fn add_all(&mut self, playlist: &str, name: &str, uris: &[String], cx: &mut Context<Self>) {
        let mut new: Vec<String> = Vec::new();
        for uri in uris {
            if !self.in_playlist(playlist, uri) && !new.contains(uri) {
                new.push(uri.clone());
            }
        }
        if new.is_empty() {
            return self.show_notice(format!("Already in {name}"), cx);
        }
        self.in_playlist.extend(new.iter().map(|u| (playlist.to_owned(), u.clone())));
        self.request(Request::AddToPlaylist { playlist: playlist.to_owned(), name: name.to_owned(), uris: new });
    }

    pub(super) fn remove_rows(&mut self, route: &Route, rows: &BTreeSet<usize>) {
        let Some(page) = self.pages.get_mut(route) else { return };
        let (plan, playlist) = (removal(&page.tracks, rows), page.header.uri.clone());
        let taken = page.remove_rows(rows);
        if *route == Route::Liked {
            for uri in &plan.gone {
                self.saved.insert(uri.clone(), false);
                if self.playback.uri() == Some(uri.as_str()) {
                    self.playback.saved = Some(false);
                }
            }
            self.unliked.extend(taken.iter().map(|(at, t)| (t.uri.clone(), (*at, t.clone()))));
            self.request(Request::Unlike(plan.gone));
        } else {
            for uri in plan.gone.iter().filter(|u| !plan.back.iter().any(|(_, b)| b == *u)) {
                self.in_playlist.remove(&(playlist.clone(), uri.clone()));
                if let Some((_, s)) = self.members.get_mut(&playlist) {
                    s.remove(uri);
                }
            }
            self.request(Request::RemoveFromPlaylist { playlist, uris: plan.gone, back: plan.back });
        }
        if self.history.current() == route && taken.len() <= FOLDS {
            self.gone.extend(taken.into_iter().map(|(at, t)| (route.clone(), at, t)));
        }
    }
}

impl Shell {
    fn here(&self, cx: &Context<Self>) -> Option<(Route, bool)> {
        let m = self.model.read(cx);
        let route = m.history.current().clone();
        let page = m.pages.get(&route).filter(|p| !p.tracks.is_empty())?;
        let own = page.complete && (route == Route::Liked || matches!(route, Route::Playlist(_)) && m.is_mine(page.header.owner_id.as_deref()));
        Some((route, own))
    }

    pub(super) fn can_remove(&self, cx: &Context<Self>) -> bool {
        self.here(cx).is_some_and(|(_, own)| own)
    }

    pub(super) fn drop_picks(&mut self, cx: &mut Context<Self>) -> bool {
        let had = !self.picks.rows.is_empty() || self.picks.doubles;
        self.picks = Default::default();
        cx.notify();
        had
    }

    pub(super) fn is_picked(&self, row: usize, uri: &str) -> bool {
        self.picks.rows.get(&row).is_some_and(|u| u == uri)
    }

    fn picked_rows(&self, cx: &Context<Self>) -> Vec<(usize, Track)> {
        let m = self.model.read(cx);
        let Some(page) = m.pages.get(m.history.current()) else { return Vec::new() };
        self.view.iter().filter_map(|&i| page.tracks.get(i).filter(|t| self.is_picked(i, &t.uri)).map(|t| (i, t.clone()))).collect()
    }

    pub(super) fn picked(&self, cx: &Context<Self>) -> Vec<Track> {
        self.picked_rows(cx).into_iter().map(|(_, t)| t).collect()
    }

    fn pick_rows(&mut self, rows: impl IntoIterator<Item = usize>, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        let Some(page) = m.pages.get(m.history.current()) else { return };
        self.picks.rows.extend(rows.into_iter().filter_map(|i| Some((i, page.tracks.get(i)?.uri.clone()))));
        cx.notify();
    }

    pub(super) fn pick_click(&mut self, row: usize, keys: Modifiers, cx: &mut Context<Self>) -> bool {
        if self.here(cx).is_none() {
            return false;
        }
        let one = keys.secondary(cx);
        if keys.shift {
            let at = |row: usize| self.view.iter().position(|&i| i == row);
            let (from, to) = (self.picks.anchor.and_then(at), at(row));
            let Some(to) = to else { return false };
            let from = from.unwrap_or(to);
            if !one {
                self.picks.rows.clear();
            }
            self.picks.anchor.get_or_insert(row);
            let range = self.view[from.min(to)..=from.max(to)].to_vec();
            self.pick_rows(range, cx);
        } else if one || !self.picks.rows.is_empty() {
            self.picks.anchor = Some(row);
            if self.picks.rows.remove(&row).is_none() {
                self.pick_rows([row], cx);
            }
            cx.notify();
        } else {
            return false;
        }
        true
    }

    pub(super) fn pick_track(&mut self, uri: &str, cx: &mut Context<Self>) {
        let row = {
            let m = self.model.read(cx);
            m.pages.get(m.history.current()).and_then(|p| p.tracks.iter().position(|t| t.uri == uri))
        };
        self.picks.anchor = row;
        self.pick_rows(row, cx);
    }

    pub(super) fn pick_everything(&mut self, cx: &mut Context<Self>) -> bool {
        let rows = self.view.to_vec();
        let listed = self.here(cx).is_some() && !rows.is_empty();
        if listed {
            self.pick_rows(rows, cx);
        }
        listed
    }

    pub(super) fn find_doubles(&mut self, page: &PageData) -> Rows {
        let edge = |t: Option<&Track>| t.map(|t| t.uri.clone()).unwrap_or_default();
        let of = (page.header.uri.clone(), page.tracks.len(), edge(page.tracks.first()), edge(page.tracks.last()));
        if let Some((_, rows)) = self.picks.found.as_ref().filter(|(known, _)| *known == of) {
            return rows.clone();
        }
        let rows = Rc::new(doubles(&page.tracks));
        self.picks.found = Some((of, rows.clone()));
        rows
    }

    pub(super) fn toggle_doubles(&mut self, rows: &Rows, cx: &mut Context<Self>) {
        let show = !self.picks.doubles;
        self.picks.rows.clear();
        self.picks.doubles = show;
        if show {
            self.pick_rows(rows.iter().flat_map(|g| g.iter().skip(1).copied()), cx);
        }
        self.list_scroll.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: px(0.) });
        cx.notify();
    }

    pub(super) fn ask_remove(&mut self, cx: &mut Context<Self>) -> bool {
        let count = self.picked(cx).len();
        if count == 0 || !self.can_remove(cx) {
            return false;
        }
        self.menu = None;
        if count == 1 {
            self.remove_picked(cx);
        } else {
            self.dialog_seq += 1;
            self.dialog = Some(Dialog::Remove { count });
        }
        cx.notify();
        true
    }

    pub(super) fn remove_picked(&mut self, cx: &mut Context<Self>) {
        let Some((route, _)) = self.here(cx) else { return };
        let rows = self.picked_rows(cx).into_iter().map(|(i, _)| i).collect();
        self.model.update(cx, |m, cx| {
            m.remove_rows(&route, &rows);
            cx.notify();
        });
        self.dialog = None;
        self.drop_picks(cx);
    }

    pub(super) fn queue_picked(&mut self, next: bool, cx: &mut Context<Self>) {
        let tracks = self.picked(cx);
        self.model.update(cx, |m, cx| {
            m.queue_all(&tracks, next, cx);
            cx.notify();
        });
        self.menu = None;
        self.drop_picks(cx);
    }

    fn picks_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let tracks = self.picked(cx);
        self.open_menu(at, Target::Tracks(tracks), cx);
        if let Some(menu) = self.menu.as_mut() {
            menu.adding = true;
        }
    }

    pub(super) fn picks_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let count = if self.picks.rows.is_empty() { 0 } else { self.picked(cx).len() };
        if count == 0 {
            return None;
        }
        let named = self.main_w >= NAMED;
        let own = self.can_remove(cx);
        let jam = self.model.read(cx).jam_live();
        let button = |id: &'static str, picture: &'static str, name: &'static str| {
            div()
                .id(id)
                .h(px(36.))
                .px(px(if named { 14. } else { 9. }))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .rounded(px(18.))
                .cursor_pointer()
                .hot(theme::key())
                .child(icon(picture, 17., theme::text()))
                .map(|d| if named { d.child(label(name, 14., FontWeight::SEMIBOLD, theme::text())) } else { d.tooltip(super::tip(name)) })
        };
        let bar = theme::floating(div(), 25.)
            .id("picks")
            .debug_selector(|| "picks".into())
            .occlude()
            .children(super::touch::steady())
            .h(px(50.))
            .pl(px(20.))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(4.))
            .child(label(songs(count), 14., FontWeight::BOLD, theme::accent()).flex_none().pr(px(8.)))
            .when(!jam, |d| d.child(button("picks-next", "next-up", "Play next").on_click(cx.listener(|this, _, _, cx| this.queue_picked(true, cx)))))
            .child(button("picks-queue", "queue", "Add to queue").on_click(cx.listener(|this, _, _, cx| this.queue_picked(false, cx))))
            .child(button("picks-add", "plus", "Add to playlist").on_click(cx.listener(|this, e: &gpui::ClickEvent, _, cx| this.picks_menu(e.position(), cx))))
            .when(own, |d| d.child(button("picks-remove", "trash", "Remove").on_click(cx.listener(|this, _, _, cx| {
                this.ask_remove(cx);
            }))))
            .child(
                super::library::icon_button("picks-close", "close").on_click(cx.listener(|this, _, _, cx| {
                    this.drop_picks(cx);
                })),
            );
        Some(super::menu::reveal(bar, "picks-in", 10.).into_any_element())
    }
}
