use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, ClipboardItem, Context, FontWeight, IntoElement, ParentElement, Pixels, Point,
    SpringAnimation, SpringConfig, Styled, Window, anchored, deferred, div, ease_out_quint, prelude::*,
};

use super::shell::Shell;
use super::touch::Hot as _;
use super::{icon, label, theme};
use super::zoom::px;
use engine::backend::Request;
use engine::files::is_file;
use engine::nav::Route;
use engine::web_api::library::{Card, Track};

const LIST_MAX_H: f32 = 240.;
const PAD: f32 = 6.;
/// Between a menu and the edges of the window.
const EDGE: f32 = 8.;
pub(super) const PROFILE_W: f32 = 200.;
const GLIDE: SpringConfig = SpringConfig::new(630.0, 43.0, 1.0);

/// A finger needs more room than a mouse.
fn item_h() -> f32 {
    if engine::mobile() { 44. } else { 36. }
}

pub(super) fn profile_h() -> f32 {
    4. * item_h() + 2. * PAD
}

pub(super) enum Target {
    Track(Track),
    Tracks(Vec<Track>),
    Card(Card),
}

pub(super) struct Menu {
    pub at: Point<Pixels>,
    pub target: Target,
    pub adding: bool,
    pub hover: Option<usize>,
    pub seq: u64,
}

pub(super) fn web_link(uri: &str) -> String {
    let mut parts = uri.split(':');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("spotify"), Some(kind), Some(id)) => format!("https://open.spotify.com/{kind}/{id}"),
        _ => uri.to_owned(),
    }
}

fn id_kind(uri: &str) -> &str {
    uri.split(':').nth(1).unwrap_or("")
}

fn key_name(key: &str) -> String {
    match key.strip_prefix("shift-") {
        Some(rest) => format!("Shift + {}", rest.to_uppercase()),
        None if key == "space" => "Space".to_owned(),
        None if key == "delete" => "Del".to_owned(),
        None => key.to_uppercase(),
    }
}

fn list_height(count: usize) -> f32 {
    (count.max(1) as f32 * item_h()).min(LIST_MAX_H)
}

fn row(id: impl Into<gpui::ElementId>, text: &str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(item_h()))
        .flex_none()
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(super::zoom::letters(14.))
        .text_color(theme::text())
        .touched(theme::selected())
        .child(text.to_owned())
}

type Act = Rc<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;

struct Rows {
    items: Vec<AnyElement>,
    keys: Vec<(&'static str, Act)>,
    ys: Vec<f32>,
    y: f32,
}

impl Rows {
    fn block(&mut self, el: impl IntoElement, height: f32) {
        self.items.push(el.into_any_element());
        self.y += height;
    }
}

impl Shell {
    pub(super) fn open_menu(&mut self, at: Point<Pixels>, target: Target, cx: &mut Context<Self>) {
        let uri = match &target {
            Target::Track(t) => Some(t.uri.clone()),
            Target::Card(c) => Some(c.uri.clone()),
            Target::Tracks(_) => None,
        };
        self.model.update(cx, |m, _| uri.into_iter().for_each(|uri| m.check_saved(uri)));
        self.menu_seq += 1;
        self.menu = Some(Menu { at, target, adding: false, hover: None, seq: self.menu_seq });
        super::touch::opened();
        cx.notify();
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
    }

    fn item(
        &self,
        rows: &mut Rows,
        id: &'static str,
        text: &str,
        key: &'static str,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let act: Act = Rc::new(act);
        if !key.is_empty() {
            rows.keys.push((key, act.clone()));
        }
        let ix = rows.ys.len();
        rows.ys.push(rows.y);
        rows.y += item_h();
        let hint = !engine::mobile() && !key.is_empty() && !self.model.read(cx).prefs.hide_shortcuts;
        row(id, text)
            .gap(px(10.))
            .when(hint, |r| r.child(super::keycap(key_name(key)).ml_auto()))
            .on_click(cx.listener(move |this, _, window, cx| act(this, window, cx)))
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                if let Some(m) = this.menu.as_mut() {
                    if *hovered && !window.last_input_was_touch() {
                        m.hover = Some(ix);
                    } else if m.hover == Some(ix) {
                        m.hover = None;
                    }
                }
                cx.notify();
            }))
    }

    fn copy_items(&self, rows: &mut Rows, uri: &str, what: &str, cx: &mut Context<Self>) {
        let link = web_link(uri);
        let raw = uri.to_owned();
        let el = self.item(rows, "m-copy", &format!("Copy {what} link"), "c", move |this, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
            this.close_menu(cx);
        }, cx);
        rows.items.push(el.into_any_element());
        let el = self.item(rows, "m-uri", "Copy Spotify URI", "x", move |this, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(raw.clone()));
            this.close_menu(cx);
        }, cx);
        rows.items.push(el.into_any_element());
    }

    fn save_item(&self, rows: &mut Rows, uri: &str, on: &str, off: &str, cx: &mut Context<Self>) {
        let saved = self.model.read(cx).is_saved(uri);
        let key = if saved && id_kind(uri) == "track" { "shift-s" } else { "s" };
        let uri = uri.to_owned();
        let el = self.item(rows, "m-save", if saved { on } else { off }, key, move |this, _, cx| {
            this.model.update(cx, |m, cx| {
                m.toggle_saved(uri.clone());
                cx.notify();
            });
            this.close_menu(cx);
        }, cx);
        rows.items.push(el.into_any_element());
    }

    fn go_item(&self, rows: &mut Rows, id: &'static str, text: &str, key: &'static str, route: Option<Route>, cx: &mut Context<Self>) {
        if let Some(r) = route {
            let el = self.item(rows, id, text, key, move |this, _, cx| this.go(r.clone(), cx), cx);
            rows.items.push(el.into_any_element());
        }
    }

    fn playlist_picker(&self, rows: &mut Rows, uris: Vec<String>, seq: u64, cx: &mut Context<Self>) {
        let mine = self.model.read(cx).my_playlists();
        let count = mine.len();
        let mut list = div().id("m-lists").max_h(px(LIST_MAX_H)).overflow_y_scroll().children(super::touch::rides("m-lists")).flex().flex_col().pl(px(8.));
        if mine.is_empty() {
            list = list.child(
                div()
                    .h(px(item_h()))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .child(label("You have no playlists yet", 13., FontWeight::NORMAL, theme::text_3())),
            );
        }
        for (i, p) in mine.into_iter().enumerate() {
            let uris = uris.clone();
            let inside = uris.iter().all(|uri| self.model.read(cx).in_playlist(&p.uri, uri));
            let item = row(("m-list", i), &p.name)
                .justify_between()
                .gap(px(12.))
                .hover(|s| s.bg(theme::selected()))
                .when(inside, |r| r.child(super::icon("liked", 16., theme::accent())));
            list = list.child(item.on_click(cx.listener(move |this, _, _, cx| {
                this.model.update(cx, |m, cx| m.add_all(&p.uri, &p.name, &uris, cx));
                this.close_menu(cx);
                if uris.len() > 1 {
                    this.drop_picks(cx);
                }
            })));
        }
        let reveal = list.with_animation(
            ("m-lists-in", seq),
            Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
            |el, d| el.opacity(d).mt(px((1. - d) * -4.)),
        );
        rows.block(reveal, list_height(count));
    }

    fn add_item(&self, rows: &mut Rows, uris: Vec<String>, adding: bool, seq: u64, cx: &mut Context<Self>) {
        let el = self
            .item(rows, "m-add", "Add to playlist", "a", |this, _, cx| {
                if let Some(m) = this.menu.as_mut() {
                    m.adding = !m.adding;
                    m.hover = None;
                }
                cx.notify();
            }, cx)
            .child(icon(if adding { "chevron-up" } else { "chevron-down" }, 14., theme::text_2()));
        rows.items.push(el.into_any_element());
        if adding {
            self.playlist_picker(rows, uris, seq, cx);
        }
    }

    fn tracks_menu(&self, rows: &mut Rows, tracks: &[Track], adding: bool, seq: u64, cx: &mut Context<Self>) {
        self.add_item(rows, tracks.iter().map(|t| t.uri.clone()).collect(), adding, seq, cx);
        if !self.model.read(cx).jam_live() {
            let el = self.item(rows, "m-next", "Play next", "n", |this, _, cx| this.queue_picked(true, cx), cx);
            rows.items.push(el.into_any_element());
        }
        let el = self.item(rows, "m-queue", "Add to queue", "w", |this, _, cx| this.queue_picked(false, cx), cx);
        rows.items.push(el.into_any_element());
        if self.can_remove(cx) {
            let el = self.item(rows, "m-remove", "Remove from this list", "delete", |this, _, cx| {
                this.ask_remove(cx);
            }, cx);
            rows.items.push(el.into_any_element());
        }
    }

    /// A file has no playlists, likes or links, only its place in the app.
    fn file_menu(&self, rows: &mut Rows, tracks: &[Track], cx: &mut Context<Self>) {
        let uris: Vec<String> = tracks.iter().map(|t| t.uri.clone()).collect();
        if self.model.read(cx).plays_files() {
            let uris = uris.clone();
            let el = self.item(rows, "m-queue", "Add to queue", "w", move |this, _, cx| {
                this.model.update(cx, |m, _| m.send(uris.iter().map(|uri| engine::player::Command::AddToQueue { uri: uri.clone() })));
                this.close_menu(cx);
                this.drop_picks(cx);
            }, cx);
            rows.items.push(el.into_any_element());
        }
        if let [t] = tracks {
            self.go_item(rows, "m-artist", "Go to artist", "r", t.artists.first().and_then(|a| Route::from_uri(&a.uri)), cx);
            self.go_item(rows, "m-album", "Go to album", "d", t.album.as_ref().and_then(|a| Route::from_uri(&a.uri)), cx);
        }
        let el = self.item(rows, "m-remove", "Remove from Your files", "delete", move |this, _, cx| {
            this.model.update(cx, |m, cx| {
                m.remove_files(uris.clone());
                cx.notify();
            });
            this.close_menu(cx);
            this.drop_picks(cx);
        }, cx);
        rows.items.push(el.into_any_element());
    }

    fn track_menu(&self, rows: &mut Rows, t: &Track, adding: bool, seq: u64, cx: &mut Context<Self>) {
        self.add_item(rows, vec![t.uri.clone()], adding, seq, cx);
        let route = self.model.read(cx).history.current().clone();
        let route_now = route.clone();
        let own_list = matches!(route, Route::Playlist(_))
            && self.model.read(cx).pages.get(&route).is_some_and(|p| self.model.read(cx).is_mine(p.header.owner_id.as_deref()));
        if own_list {
            let uri = t.uri.clone();
            let el = self.item(rows, "m-remove", "Remove from this playlist", "", move |this, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.remove_from_playlist(&route, &uri);
                    cx.notify();
                });
                this.close_menu(cx);
            }, cx);
            rows.items.push(el.into_any_element());
        }
        if !self.model.read(cx).jam_live() {
            let track = t.clone();
            let el = self.item(rows, "m-next", "Play next", "n", move |this, _, cx| {
                this.model.update(cx, |m, cx| m.queue_all(std::slice::from_ref(&track), true, cx));
                this.close_menu(cx);
            }, cx);
            rows.items.push(el.into_any_element());
        }
        let held = engine::queue::Held { uri: t.uri.clone(), name: t.name.clone(), artists: t.artist_line(), cover: t.cover.clone() };
        let el = self.item(rows, "m-queue", "Add to queue", "w", move |this, _, cx| {
            this.model.update(cx, |m, _| m.queue_add(held.clone()));
            this.close_menu(cx);
        }, cx);
        rows.items.push(el.into_any_element());
        if self.model.read(cx).pages.get(&route_now).is_some_and(|p| p.has_track(&t.uri)) {
            let uri = t.uri.clone();
            let el = self.item(rows, "m-pick", "Select", "e", move |this, _, cx| {
                this.pick_track(&uri, cx);
                this.close_menu(cx);
            }, cx);
            rows.items.push(el.into_any_element());
        }
        if self.model.read(cx).jam.is_none() {
            let uri = t.uri.clone();
            let el = self.item(rows, "m-jam", "Start a Jam", "j", move |this, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.start_jam(Some(uri.clone()));
                    m.open_devices();
                    cx.notify();
                });
                this.close_menu(cx);
            }, cx);
            rows.items.push(el.into_any_element());
        }
        self.save_item(rows, &t.uri, "Remove from Liked Songs", "Save to Liked Songs", cx);
        self.go_item(rows, "m-artist", "Go to artist", "r", t.artists.first().and_then(|a| Route::from_uri(&a.uri)), cx);
        self.go_item(rows, "m-album", "Go to album", "d", t.album.as_ref().and_then(|a| Route::from_uri(&a.uri)), cx);
        self.copy_items(rows, &t.uri, "song", cx);
    }

    fn card_menu(&self, rows: &mut Rows, c: &Card, cx: &mut Context<Self>) {
        let uri = c.uri.clone();
        let el = self.item(rows, "m-play", "Play", "space", move |this, _, cx| {
            this.play(Some(uri.clone()), Vec::new(), String::new(), cx);
            this.close_menu(cx);
        }, cx);
        rows.items.push(el.into_any_element());
        let kind = id_kind(&c.uri);
        let mine = self.model.read(cx).is_mine(c.owner_id.as_deref());
        if kind == "artist" {
            self.save_item(rows, &c.uri, "Unfollow", "Follow", cx);
        } else if !mine {
            self.save_item(rows, &c.uri, "Remove from Your Library", "Add to Your Library", cx);
        }
        let pinned = self.model.read(cx).prefs.pinned(&c.uri);
        let uri = c.uri.clone();
        let el = self.item(rows, "m-pin", if pinned { "Unpin" } else { "Pin" }, "f", move |this, _, cx| {
            this.model.update(cx, |m, cx| {
                m.toggle_pin(&uri);
                cx.notify();
            });
            this.close_menu(cx);
        }, cx);
        rows.items.push(el.into_any_element());
        if mine {
            self.own_playlist_items(rows, c, cx);
        }
        self.copy_items(rows, &c.uri, kind, cx);
    }

    fn own_playlist_items(&self, rows: &mut Rows, c: &Card, cx: &mut Context<Self>) {
        let description = self
            .model
            .read(cx)
            .pages
            .values()
            .find(|p| p.header.uri == c.uri)
            .map(|p| p.header.description.clone())
            .unwrap_or_default();
        let (uri, name) = (c.uri.clone(), c.name.clone());
        let el = self.item(rows, "m-edit", "Edit details", "e", move |this, window, cx| {
            this.edit_playlist(uri.clone(), name.clone(), description.clone(), window, cx)
        }, cx);
        rows.items.push(el.into_any_element());
        if let Some(public) = c.public {
            let uri = c.uri.clone();
            let el = self.item(rows, "m-public", if public { "Make private" } else { "Make public" }, "v", move |this, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.set_public(&uri, !public);
                    cx.notify();
                });
                this.close_menu(cx);
            }, cx);
            rows.items.push(el.into_any_element());
        }
        let (uri, name) = (c.uri.clone(), c.name.clone());
        let el = self
            .item(rows, "m-delete", "Delete", "q", move |this, _, cx| this.ask_delete(uri.clone(), name.clone(), cx), cx);
        rows.items.push(el.into_any_element());
    }

    fn menu_rows(&self, menu: &Menu, cx: &mut Context<Self>) -> Rows {
        let mut rows = Rows { items: Vec::new(), keys: Vec::new(), ys: Vec::new(), y: 0. };
        match &menu.target {
            Target::Track(t) if is_file(&t.uri) => self.file_menu(&mut rows, std::slice::from_ref(t), cx),
            Target::Tracks(t) if t.iter().all(|t| is_file(&t.uri)) => self.file_menu(&mut rows, t, cx),
            Target::Track(t) => self.track_menu(&mut rows, t, menu.adding, menu.seq, cx),
            Target::Tracks(t) => self.tracks_menu(&mut rows, t, menu.adding, menu.seq, cx),
            Target::Card(c) => self.card_menu(&mut rows, c, cx),
        }
        rows
    }

    pub(super) fn press_menu_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.menu.as_ref() else { return false };
        let rows = self.menu_rows(menu, cx);
        let Some((_, act)) = rows.keys.into_iter().find(|(k, _)| *k == key) else { return false };
        act(self, window, cx);
        true
    }

    pub(super) fn menu_layer(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let (seq, hover) = (menu.seq, menu.hover);
        let rows = self.menu_rows(menu, cx);
        let glider = hover.and_then(|ix| rows.ys.get(ix).copied()).map(|y| {
            div()
                .absolute()
                .left(px(PAD))
                .right(px(PAD))
                .h(px(item_h()))
                .rounded(px(8.))
                .bg(theme::selected())
                .with_spring(("m-glide", seq), SpringAnimation::new(GLIDE).to(px(PAD + y)), |el, top| el.top(top))
        });
        let (above, right, below, left) = super::room::now().covered;
        let edges = gpui::Edges { top: px(above + EDGE), right: px(right + EDGE), bottom: px(below + EDGE), left: px(left + EDGE) };
        let card = popup(260.)
            .id("menu")
            .max_h(window.viewport_size().height - edges.top - edges.bottom)
            .overflow_y_scroll()
            .children(super::touch::rides("menu"))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_menu(cx)))
            .children(glider)
            .children(rows.items);
        let card = reveal(card, ("m-open", seq), -6.);
        Some(deferred(anchored().position(menu.at).snap_to_window_with_margin(edges).child(card)).with_priority(1).into_any_element())
    }

    pub(super) fn profile_menu(&self, list_w: f32, cx: &mut Context<Self>) -> Option<gpui::Div> {
        self.model.read(cx).me.as_ref()?;
        let rows = div()
            .w(px(list_w))
            .h(px(profile_h() - 4.))
            .px(px(PAD))
            .pt(px(PAD - 4.))
            .pb(px(PAD))
            .flex()
            .flex_col()
            .child(
                row("p-account", "Account")
                    .justify_between()
                    .hover(|s| s.bg(theme::selected()))
                    .child(super::icon("external", 16., theme::text_2()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        super::open_page("https://www.spotify.com/account/overview/", cx);
                        this.profile.open = false;
                        cx.notify();
                    })),
            )
            .child(row("p-profile", "Profile").hover(|s| s.bg(theme::selected())).on_click(cx.listener(|this, _, _, cx| {
                this.profile.open = false;
                this.go(Route::Profile, cx);
            })))
            .child(row("p-settings", "Settings").hover(|s| s.bg(theme::selected())).on_click(cx.listener(|this, _, _, cx| {
                this.profile.open = false;
                this.go(Route::Settings, cx);
            })))
            .child(row("p-logout", "Log out").hover(|s| s.bg(theme::selected())).on_click(cx.listener(|this, _, _, cx| {
                this.profile.open = false;
                this.model.read(cx).request(Request::SignOut);
                cx.notify();
            })));
        Some(rows)
    }
}

pub(super) fn popup(width: f32) -> gpui::Div {
    div()
        .relative()
        .w(px(width))
        .p(px(PAD))
        .rounded(px(18.))
        .bg(theme::raised())
        .border_1()
        .border_color(theme::track())
        .shadow(vec![theme::drop_shadow(0.45, 16., 44.)])
        .flex()
        .flex_col()
        .occlude()
}

const STAGGER_STEP: f32 = 25.;
const STAGGER_RUN: f32 = 200.;
const STAGGER_MAX: usize = 10;

pub(super) fn stagger<E: IntoElement + Styled + 'static>(el: E, id: impl Into<gpui::ElementId>, index: usize) -> gpui::AnyElement {
    if index >= STAGGER_MAX {
        return el.into_any_element();
    }
    let delay = STAGGER_STEP * index as f32;
    let total = delay + STAGGER_RUN;
    el.with_animation(id, Animation::new(Duration::from_millis(total as u64)), move |el, d| {
        let k = ease_out_quint()(((d * total - delay) / STAGGER_RUN).clamp(0., 1.));
        el.opacity(k)
    })
    .into_any_element()
}

pub(super) fn reveal<E: IntoElement + Styled + 'static>(card: E, id: impl Into<gpui::ElementId>, from: f32) -> impl IntoElement {
    slide(card, id, 0., from)
}

pub(super) fn slide<E: IntoElement + Styled + 'static>(card: E, id: impl Into<gpui::ElementId>, dx: f32, dy: f32) -> impl IntoElement {
    card.with_animation(id, Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()), move |el, d| {
        el.opacity(d).left(px((1. - d) * dx)).top(px((1. - d) * dy))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_kinds_from_uris() {
        assert_eq!(web_link("spotify:album:abc"), "https://open.spotify.com/album/abc");
        assert_eq!(web_link("nope"), "nope");
        assert_eq!(id_kind("spotify:playlist:x"), "playlist");
    }

    #[test]
    fn picker_height_caps_and_has_room_for_the_empty_line() {
        assert_eq!(list_height(0), item_h());
        assert_eq!(list_height(3), 3. * item_h());
        assert_eq!(list_height(50), LIST_MAX_H);
    }
}
