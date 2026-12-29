//! The quick search: songs, places and settings in one list.
use std::time::Duration;

use gpui::{AnyElement, Context, Entity, Focusable, FontWeight, IntoElement, MouseButton, ParentElement, Styled, Window, div, prelude::*};

use super::layouts::Kind;
use super::layouts::parts::Spot;
use super::shell::Shell;
use super::text_input::{InputEvent, TextInput};
use super::touch::Hot as _;
use super::zoom::px;
use super::{Model, art, icon, label, theme};
use engine::backend::Request;
use engine::look::{Shuffle, Theme};
use engine::nav::Route;

const WIDE: f32 = 600.;
const ROW: f32 = 56.;
const MOST: usize = 8;
const SONGS: usize = 5;
const TYPING: Duration = Duration::from_millis(250);

pub(super) struct Quick {
    pub open: bool,
    field: Entity<TextInput>,
    at: usize,
    asked: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Go {
    To(Route),
    Files,
    Song(String),
    List(String),
    Dj,
    Shuffle(Shuffle),
    Theme(Theme),
    Layout(Kind),
    Setting(&'static str),
    /// The whole page with everything Spotify found.
    All(String),
}

#[derive(Clone, Debug)]
pub(super) struct Hit {
    pub name: String,
    pub about: String,
    pub cover: Option<String>,
    pub round: bool,
    pub go: Go,
}

impl Hit {
    fn new(name: impl Into<String>, about: impl Into<String>, go: Go) -> Self {
        Self { name: name.into(), about: about.into(), cover: None, round: false, go }
    }
}

/// How well it fits what was typed. Less is better.
fn rank(hit: &Hit, typed: &str) -> Option<usize> {
    let (name, about) = (hit.name.to_lowercase(), hit.about.to_lowercase());
    if name.starts_with(typed) {
        Some(0)
    } else if name.split_whitespace().any(|w| w.starts_with(typed)) {
        Some(1)
    } else if typed.split_whitespace().all(|w| name.contains(w) || about.contains(w)) {
        Some(2)
    } else {
        None
    }
}

impl Model {
    /// Everything the app itself can open or change.
    fn commands(&self) -> Vec<Hit> {
        let spots = [Spot::Home, Spot::Drift, Spot::Library, Spot::Settings, Spot::NextUp];
        let mut out: Vec<Hit> = spots.into_iter().filter(|&s| self.leads_to(s)).map(|s| Hit::new(s.name(), "Page", Go::To(s.route()))).collect();
        out.push(Hit::new("Liked Songs", "Playlist", Go::To(Route::Liked)));
        out.push(Hit::new("Your files", "Music on this device", Go::Files));
        if self.prefs.dj_x {
            out.push(Hit::new("DJ X", "Made by Spotify", Go::Dj));
        }
        out.extend(Shuffle::ALL.iter().map(|&s| Hit::new(s.name(), "Shuffle", Go::Shuffle(s))));
        out.extend(Theme::ALL.iter().map(|&t| Hit::new(t.name(), "Theme", Go::Theme(t))));
        out.extend(Kind::ALL.iter().map(|&k| Hit::new(k.name(), "Layout", Go::Layout(k))));
        out.extend(super::options::names(self).into_iter().map(|(name, group)| Hit::new(name, format!("Setting in {group}"), Go::Setting(name))));
        out
    }

    fn own_lists(&self) -> Vec<Hit> {
        let Some(l) = &self.library else { return Vec::new() };
        let cards = [&l.playlists, &l.albums, &l.artists, &l.shows].into_iter().flatten();
        cards
            .map(|c| {
                let go = Route::from_uri(&c.uri).map_or_else(|| Go::List(c.uri.clone()), Go::To);
                Hit { name: c.name.clone(), about: c.subtitle.clone(), cover: c.thumb.clone().or(c.image.clone()), round: c.round, go }
            })
            .collect()
    }

    pub(super) fn hits(&self, typed: &str) -> Vec<Hit> {
        let typed = typed.trim().to_lowercase();
        if typed.is_empty() {
            let recent = self.prefs.recent_searches.iter().take(4).map(|q| Hit::new(q.clone(), "You searched for this", Go::All(q.clone())));
            let places = [Spot::Drift, Spot::Library, Spot::Settings].into_iter().filter(|&s| self.leads_to(s)).map(|s| Hit::new(s.name(), "Page", Go::To(s.route())));
            return recent.chain(places).collect();
        }
        let mut own: Vec<(usize, Hit)> = self.commands().into_iter().chain(self.own_lists()).filter_map(|h| Some((rank(&h, &typed)?, h))).collect();
        own.sort_by_key(|(rank, _)| *rank);
        let found = self.search.as_ref().filter(|(q, _)| q.trim().to_lowercase() == typed).map(|(_, r)| r);
        let songs: Vec<Hit> = found
            .iter()
            .flat_map(|r| &r.tracks)
            .take(SONGS)
            .map(|t| Hit { name: t.name.clone(), about: t.artist_line(), cover: t.cover.clone().or(t.art.clone()), round: false, go: Go::Song(t.uri.clone()) })
            .collect();
        let room = MOST - 1 - songs.len();
        // What is spelled the same comes first, whether it is a place or a song.
        let mut out: Vec<Hit> = own.into_iter().take(room).map(|(_, h)| h).collect();
        out.extend(songs);
        if self.signed_in() {
            out.push(Hit::new(format!("Search Spotify for “{}”", typed), "", Go::All(typed)));
        }
        out
    }
}

impl Quick {
    pub fn new(cx: &mut Context<Shell>) -> Self {
        let field = cx.new(|cx| TextInput::new("Try ember, shuffle or a song", cx).letter(18.));
        cx.subscribe(&field, |this, _, ev: &InputEvent, cx| match ev {
            InputEvent::Changed(q) => this.quick_typed(q.clone(), cx),
            InputEvent::Submit(_) => this.quick_enter(cx),
        })
        .detach();
        Self { open: false, field, at: 0, asked: 0 }
    }
}

impl Shell {
    pub(super) fn open_quick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() || self.quick.open {
            return;
        }
        if !self.quick_ready(cx) {
            return self.open_search(window, cx);
        }
        self.menu = None;
        (self.quick.open, self.quick.at) = (true, 0);
        self.quick.field.update(cx, |f, cx| f.set_text("", cx));
        window.focus(&self.quick.field.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    /// Before someone signed in there is nothing to search.
    fn quick_ready(&self, cx: &Context<Self>) -> bool {
        !super::room::phone() && self.model.read(cx).door() == super::setup::Door::App
    }

    pub(super) fn close_quick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick.open = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn quick_typed(&mut self, typed: String, cx: &mut Context<Self>) {
        self.quick.at = 0;
        self.quick.asked += 1;
        let (asked, typed) = (self.quick.asked, typed.trim().to_owned());
        cx.notify();
        if typed.chars().count() < 2 || !self.model.read(cx).signed_in() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING).await;
            this.update(cx, |this, cx| {
                if this.quick.open && this.quick.asked == asked {
                    this.model.read(cx).request(Request::Search(typed));
                }
            })
            .ok();
        })
        .detach();
    }

    fn quick_hits(&self, cx: &Context<Self>) -> Vec<Hit> {
        self.model.read(cx).hits(self.quick.field.read(cx).text())
    }

    fn quick_enter(&mut self, cx: &mut Context<Self>) {
        if let Some(hit) = self.quick_hits(cx).into_iter().nth(self.quick.at) {
            self.quick_go(hit.go, cx);
        }
    }

    /// The arrow keys move through the list while someone types.
    pub(super) fn quick_step(&mut self, by: isize, cx: &mut Context<Self>) {
        let many = self.quick_hits(cx).len().max(1) as isize;
        self.quick.at = (self.quick.at as isize + by).rem_euclid(many) as usize;
        cx.notify();
    }

    fn quick_go(&mut self, go: Go, cx: &mut Context<Self>) {
        self.quick.open = false;
        match go {
            Go::To(route) => self.go(route, cx),
            Go::Files => self.open_files(cx),
            Go::Song(uri) => self.play(None, vec![uri.clone()], uri, cx),
            Go::List(uri) => self.play(Some(uri), Vec::new(), String::new(), cx),
            Go::Dj => self.model.update(cx, |m, cx| {
                m.play_dj();
                m.tell_if_waiting(cx);
            }),
            Go::Shuffle(mode) => self.model.update(cx, |m, cx| {
                m.pick_shuffle(mode);
                m.show_notice(format!("Shuffle: {}", mode.name()), cx);
            }),
            Go::Theme(theme) => self.change_look(|look| look.theme = theme, cx),
            Go::Layout(kind) => self.pick_layout(kind, cx),
            Go::Setting(name) => self.find_setting(name, cx),
            Go::All(q) => {
                self.go(Route::Search(q.clone()), cx);
                self.search.update(cx, |s, cx| s.set_text(&q, cx));
                self.on_search(q, true, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn quick_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.quick.open {
            return None;
        }
        if !self.quick_ready(cx) {
            self.quick.open = false;
            return None;
        }
        let hits = self.quick_hits(cx);
        let at = self.quick.at.min(hits.len().saturating_sub(1));
        let covers: Vec<_> = self.model.update(cx, |m, _| hits.iter().map(|h| m.cover(h.cover.as_deref())).collect());
        let rows = hits.into_iter().zip(covers).enumerate().map(|(i, (hit, cover))| {
            let sign = |name: &'static str| {
                div().size(px(40.)).flex_none().rounded(px(theme::corner(40.))).bg(theme::haze()).flex().items_center().justify_center().child(icon(name, 20., theme::soft())).into_any_element()
            };
            let face = match &hit.go {
                Go::Dj => super::dj::tile(40.),
                Go::To(Route::Liked) => super::library::liked_tile(40.),
                Go::Files => super::files::tile(40.),
                Go::To(route) if hit.about == "Page" => sign(Spot::of(route).map_or("home", Spot::sign)),
                Go::Shuffle(_) => sign("shuffle"),
                Go::Theme(_) => sign("palette"),
                Go::Layout(_) => sign("grid"),
                Go::Setting(_) => sign("sliders"),
                Go::All(_) => sign("search"),
                _ => art(cover, px(40.), hit.round),
            };
            let go = hit.go.clone();
            div()
                .id(("quick-hit", i))
                .debug_selector(move || format!("quick-hit-{i}"))
                .h(px(ROW))
                .px(px(12.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(14.))
                .rounded(px(10.))
                .cursor_pointer()
                .when(i == at, |d| d.bg(theme::key()))
                .when(i != at, |d| d.hot(theme::haze()))
                .child(face)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(label(hit.name, 14., FontWeight::SEMIBOLD, theme::text()).truncate())
                        .when(!hit.about.is_empty(), |d| d.child(label(hit.about, 13., FontWeight::NORMAL, theme::soft()).truncate())),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    this.quick_go(go.clone(), cx);
                }))
        });
        let rows: Vec<_> = rows.map(IntoElement::into_any_element).collect();
        let press = self.quick.field.read(cx).focus_handle(cx);
        let field = div()
            .h(px(60.))
            .flex_none()
            .px(px(20.))
            .flex()
            .items_center()
            .gap(px(14.))
            .border_b_1()
            .border_color(theme::line())
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&press, cx))
            .child(icon("search", 22., theme::soft()))
            .child(div().flex_1().min_w_0().child(self.quick.field.clone()));
        let nothing = rows.is_empty().then(|| label("Nothing found", 14., FontWeight::NORMAL, theme::soft()).px(px(12.)).py(px(18.)));
        let list = div().id("quick-list").min_h_0().overflow_y_scroll().p(px(8.)).flex().flex_col().children(rows).children(nothing);
        let card = theme::floating(div(), 20.)
            .debug_selector(|| "quick".into())
            .occlude()
            .w(px(WIDE))
            .max_h(px((super::room::now().tall - 120.).clamp(200., 580.)))
            .overflow_hidden()
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_quick(window, cx)))
            .child(field)
            .child(list);
        // While this is open the arrow keys belong to it.
        let keys = div()
            .key_context("Quick")
            .capture_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                match e.keystroke.key.as_str() {
                    "down" => this.quick_step(1, cx),
                    "up" => this.quick_step(-1, cx),
                    "escape" => this.close_quick(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(super::menu::reveal(card, "quick-in", -8.));
        let shade = div().absolute().inset_0().occlude().bg(gpui::rgba(0x00000073)).pt(px(72. + super::room::now().covered.0)).flex().justify_center().items_start().child(keys);
        let _ = window;
        Some(shade.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_names_come_first() {
        let (tx, _rx) = async_channel::unbounded();
        let mut m = Model::new(tx);
        m.prefs = Default::default();
        m.setup.status.client_id = true;
        (m.playback.logged_in, m.playback.signed_in) = (Some(false), Some(false));
        assert!(m.hits("drift").iter().all(|h| h.name != "Drift"), "it needs Spotify");
        (m.playback.logged_in, m.playback.signed_in) = (Some(true), Some(true));
        m.playback.health = engine::player::Health::Running;
        m.library = Some(engine::web_api::library::Library {
            playlists: vec![engine::web_api::library::Card { uri: "spotify:playlist:1".into(), name: "Rainy drift".into(), ..Default::default() }],
            ..Default::default()
        });
        let names = |m: &Model, q: &str| m.hits(q).into_iter().map(|h| h.name).collect::<Vec<_>>();
        assert_eq!(names(&m, "drift")[..2], ["Drift", "Rainy drift"]);
        assert_eq!(m.hits("ember")[0].go, Go::Theme(Theme::Ember));
        assert_eq!(m.hits("fresh")[0].go, Go::Shuffle(Shuffle::Fresh));
        assert_eq!(m.hits("tiles")[0].go, Go::Layout(Kind::Tiles));
        assert!(!names(&m, "dj x").contains(&"DJ X".to_owned()), "it is off until someone turns it on");
        assert!(m.hits("a").len() <= MOST, "the list stays short");
    }
}
