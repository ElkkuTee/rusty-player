use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, Entity, FontWeight, Image, IntoElement, ParentElement, Pixels, Render,
    Styled, Window, div, prelude::*,
};

use super::library::icon_button;
use super::shell::{EDGE, SIDE_W};
use super::leave::Leavings;
use super::{Model, SideTab, art, icon, label, theme};
use super::zoom::px;
use super::touch::Hot as _;
use engine::backend::Request;
use engine::player::QueueEntry;
use engine::queue::Held;
use engine::state::fmt_time;


const QUEUED: &str = "Next in queue";
pub(super) const DEV_HEAD: f32 = 36.;
pub(super) const DEV_PAD: f32 = 16.;
const DEV_ROW: f32 = 52.;
const DEV_MAX: f32 = 320.;

const TABS: [(SideTab, &str); 3] = [(SideTab::Playing, "Playing"), (SideTab::Queue, "Queue"), (SideTab::Recent, "Recently played")];

pub(super) fn devices_visible(m: &Model) -> f32 {
    // The words for an empty list need the room of two.
    let rows = if m.devices.is_empty() { 2 } else { m.devices.len() } as f32;
    2. * DEV_PAD + (DEV_HEAD + rows * DEV_ROW).min(DEV_MAX) + m.jam_h.get()
}

pub fn group_queue(upcoming: &[QueueEntry]) -> Vec<(&'static str, Vec<&QueueEntry>)> {
    let mut groups: Vec<(&'static str, Vec<&QueueEntry>)> = Vec::new();
    for q in upcoming {
        let title = match q.source.as_str() {
            "queue" => QUEUED,
            "autoplay" => "Next up",
            _ => "Next from",
        };
        match groups.iter_mut().find(|(t, _)| *t == title) {
            Some((_, list)) => list.push(q),
            None => groups.push((title, vec![q])),
        }
    }
    groups
}

#[derive(Clone, Copy)]
enum Tap {
    Play,
    Skip(usize),
    Held(usize),
    Gone(usize),
}

struct Row {
    image: Option<Arc<Image>>,
    title: String,
    artist: String,
    uri: String,
    /// How long it is, or nothing where nobody knows.
    time: String,
    tap: Tap,
}

struct HeldDrag {
    index: usize,
    name: gpui::SharedString,
}

pub(super) struct DragGhost(pub(super) gpui::SharedString);

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().px(px(12.)).py(px(8.)).rounded(px(10.)).bg(theme::raised()).child(label(self.0.clone(), 13., FontWeight::SEMIBOLD, theme::text()))
    }
}

/// Which part of the side a view shows. Layouts put them in different places.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    /// The panel that slides open, with everything in it.
    Panel,
    /// Only the devices, in a card over the page.
    Devices,
    /// Only the next songs, in a panel or on a page of their own.
    Next,
}

pub struct Side {
    pub(super) model: Entity<Model>,
    part: Part,
    last_tab: SideTab,
    came_from: f32,
    shown: super::library::Linger,
    held_gone: Leavings<Held>,
    held_rows: Rc<RefCell<Vec<Pixels>>>,
}

/// Everything of the big player on a phone that is not the cover.
const PHONE_REST: f32 = 356.;

/// As wide as the card, or as the phone lets it be with the buttons below it.
fn art_w() -> f32 {
    let room = super::room::now();
    if !room.phone {
        return 302.;
    }
    let (above, right, below, left) = room.covered;
    let (wide, tall) = (room.wide - left - right, room.tall - above - below);
    if room.lying { (wide * 0.42).min(tall - 40.) } else { (wide - 40.).min(tall - PHONE_REST) }.max(96.).floor()
}

fn nothing_next(dj: bool) -> &'static str {
    if dj { "The DJ picks the next song" } else { "Songs you play show up here" }
}

impl Side {
    pub fn new(model: Entity<Model>, part: Part, cx: &mut Context<Self>) -> Self {
        cx.observe(&model, |_, _, cx| cx.notify()).detach();
        let last_tab = model.read(cx).side_tab;
        Self {
            model,
            part,
            last_tab,
            came_from: 0.,
            shown: Default::default(),
            held_gone: Leavings::default(),
            held_rows: Rc::default(),
        }
    }

    fn tabs(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.model.read(cx).side_tab;
        let lists = &TABS[1..];
        let at = lists.iter().position(|(t, _)| *t == current).unwrap_or(0);
        let items: Vec<(gpui::SharedString, super::pills::OnPick)> = lists
            .iter()
            .map(|&(tab, name)| {
                let pick: super::pills::OnPick = Box::new(cx.listener(move |this, _, _, cx| {
                    this.model.update(cx, |m, cx| {
                        if m.side_tab == tab {
                            m.close_side();
                            cx.notify();
                            return;
                        }
                        m.side_tab = tab;
                        if tab == SideTab::Recent {
                            m.request(Request::LoadHome);
                        }
                        cx.notify();
                    })
                }));
                (name.into(), pick)
            })
            .collect();
        div().flex_1().p(px(4.)).rounded_full().bg(theme::well()).child(super::pills::pills("side-tabs", items, at, 0., false, Some(SIDE_W - 86.), window))
    }

    fn close_button(id: &'static str, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        icon_button(id, "close").on_click(cx.listener(|this, _, _, cx| {
            this.model.update(cx, |m, cx| {
                m.close_side();
                cx.notify();
            })
        }))
    }

    fn playing(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let phone = super::room::phone();
        let Some(item) = self.model.read(cx).front().cloned() else {
            if phone {
                let picture = if self.model.read(cx).dj_talks() { super::dj::tile(art_w()) } else { art(None, px(art_w()), false) };
                return vec![div().flex_1().flex().items_center().justify_center().child(picture).into_any_element()];
            }
            let text = label("Play a song and it shows up here", 14., FontWeight::NORMAL, theme::text_2());
            return vec![div().h(px(36.)).flex().items_center().justify_between().child(text).child(Self::close_button("side-close-empty", cx)).into_any_element()];
        };
        let cover = self.model.update(cx, |m, _| m.cover(item.cover("large")));
        let picture = div().relative().flex_none().group("side-art").when(phone, |d| d.children(self.glow(18., 14., cx))).child(art(cover, px(art_w()), false));
        if phone {
            return vec![div().flex_1().flex().items_center().justify_center().child(picture).into_any_element()];
        }
        let close = Self::close_button("side-close-art", cx).bg(theme::bar());
        let picture = picture.child(div().absolute().top(px(10.)).right(px(10.)).opacity(0.).group_hover("side-art", |s| s.opacity(1.)).child(close));
        let words = div()
            .px(px(4.))
            .pt(px(8.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(label(item.name().to_owned(), 24., FontWeight::BOLD, theme::text()).line_height(gpui::relative(1.2)))
            .child(label(item.artists(), 15., FontWeight::NORMAL, theme::soft()));
        let mut out = vec![picture.into_any_element(), words.into_any_element()];
        out.extend(self.queue_sections(Some(4), cx));
        out
    }

    /// The light of the cover's own colour behind it.
    fn glow(&self, top: f32, left: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.model.read(cx).front()?;
        let tint = self.model.update(cx, |m, cx| {
            let url = m.front().and_then(|i| i.cover("large")).map(str::to_owned);
            m.tint(url.as_deref(), cx)
        });
        Some(super::motion::blend("side-glow", tint.unwrap_or(theme::selected()), move |colour| {
            div().absolute().top(px(top)).left(px(left)).size(px(art_w() - 28.)).rounded(px(40.)).shadow(vec![theme::glow(colour, 0.5, 46.)]).into_any_element()
        }).into_any_element())
    }

    fn remove_held(&mut self, row: usize, cx: &mut Context<Self>) {
        let slot = self.held_gone.slot(row);
        let item = self.model.read(cx).held.items().get(row).cloned();
        if let (Some(item), Some(&height)) = (item, self.held_rows.borrow().get(slot)) {
            self.held_gone.add(slot, item, height);
        }
        self.model.update(cx, |m, cx| {
            m.held.remove(row);
            cx.notify();
        });
    }

    fn rows(&self, title: Option<String>, rows: Vec<Row>, cx: &mut Context<Self>) -> AnyElement {
        let first_held = rows.iter().position(|r| matches!(r.tap, Tap::Held(_) | Tap::Gone(_)));
        let heights = self.held_rows.clone();
        div()
            .when_some(first_held, |d, first| {
                d.on_children_prepainted(move |children, _, _| {
                    *heights.borrow_mut() = children[first + 1..].iter().map(|b| b.size.height).collect();
                })
            })
            .flex()
            .flex_col()
            .children(title.map(|t| div().px(px(6.)).pt(px(8.)).pb(px(4.)).child(label(t, 13., FontWeight::BOLD, theme::text()))))
            .children(rows.into_iter().enumerate().map(|(i, r)| {
                let (uri, tap) = (r.uri, r.tap);
                let name: gpui::SharedString = r.title.clone().into();
                let row = div()
                    .id(gpui::ElementId::Name(format!("side-{uri}-{i}").into()))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .py(px(6.))
                    .px(px(6.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .hot(theme::raised())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.model.update(cx, |m, cx| {
                            match tap {
                                Tap::Play => m.play_in(None, vec![uri.clone()], uri.clone()),
                                Tap::Skip(n) => m.skip_to(n),
                                Tap::Held(n) => m.jump_held(n),
                                Tap::Gone(_) => {}
                            }
                            m.tell_if_waiting(cx);
                            cx.notify();
                        });
                    }))
                    .when_some(if let Tap::Held(n) = tap { Some(n) } else { None }, |d, n| {
                        d.on_drag(HeldDrag { index: n, name: name.clone() }, |drag, _, _, cx| cx.new(|_| DragGhost(drag.name.clone())))
                            .drag_over::<HeldDrag>(|s, _, _, _| s.bg(theme::raised()))
                            .on_drop(cx.listener(move |this, drag: &HeldDrag, _, cx| {
                                this.model.update(cx, |m, cx| {
                                    m.held.move_item(drag.index, n);
                                    cx.notify();
                                });
                            }))
                    })
                    .child(art(r.image, px(40.), false))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap(px(2.))
                            .min_w_0()
                            .child(label(r.title, 14., FontWeight::SEMIBOLD, theme::text()).truncate())
                            .child(label(r.artist, 12., FontWeight::NORMAL, theme::text_2()).truncate()),
                    )
                    .child(label(r.time, 12., FontWeight::NORMAL, theme::text_2()).flex_none())
                    .when_some(if let Tap::Held(n) = tap { Some(n) } else { None }, |d, n| {
                        d.child(
                            div()
                                .id(("held-remove", n))
                                .flex_none()
                                .p(px(if engine::mobile() { 12. } else { 6. }))
                                .rounded(px(if engine::mobile() { 19. } else { 8. }))
                                .hot(theme::panel())
                                .child(icon("close", 14., theme::text_2()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.remove_held(n, cx);
                                })),
                        )
                    });
                match tap {
                    Tap::Gone(slot) => self.held_gone.at(slot).map_or(div(), |l| l.fold(row, px(0.))).into_any_element(),
                    _ => row.into_any_element(),
                }
            }))
            .into_any_element()
    }

    fn queue_sections(&self, limit: Option<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let sections: Vec<(String, Vec<Row>)> = self.model.update(cx, |m, _| {
            let context = m.context_name();
            let (upcoming, dj) = (m.next_up(), m.plays_dj());
            let mut held: Vec<(Held, Tap)> = m.held.items().iter().cloned().enumerate().map(|(i, h)| (h, Tap::Held(i))).collect();
            for l in self.held_gone.iter() {
                held.insert(l.at.min(held.len()), (l.item.clone(), Tap::Gone(l.at)));
            }
            let held: Vec<Row> = held
                .into_iter()
                .map(|(h, tap)| Row { image: m.cover(h.cover.as_deref()), title: h.name, artist: h.artists, uri: h.uri, time: String::new(), tap })
                .collect();
            let mut held = Some(held);
            let mut flat: Vec<(String, Row)> = Vec::new();
            for (title, list) in group_queue(&upcoming) {
                if title != QUEUED
                    && let Some(rows) = held.take()
                {
                    flat.extend(rows.into_iter().map(|r| (QUEUED.to_owned(), r)));
                }
                let name = match (title, &context) {
                    ("Next from", Some(c)) => format!("Next from: {c}"),
                    ("Next from", None) => "Next up".to_owned(),
                    (t, _) => t.to_owned(),
                };
                for q in list.into_iter().filter(|q| !dj || !super::dj::is_talk(&q.item)) {
                    let small = q.item.cover("small").map(str::to_owned);
                    let tap = Tap::Skip(upcoming.iter().position(|e| std::ptr::eq(e, q)).unwrap_or(0));
                    flat.push((name.clone(), Row { image: m.cover(small.as_deref()), title: q.item.name().to_owned(), artist: q.item.artists(), uri: q.item.uri.clone(), time: Some(q.item.duration_ms()).filter(|ms| *ms > 0.).map(fmt_time).unwrap_or_default(), tap }));
                }
                if title == QUEUED
                    && let Some(rows) = held.take()
                {
                    flat.extend(rows.into_iter().map(|r| (QUEUED.to_owned(), r)));
                }
            }
            if let Some(rows) = held.take() {
                flat.extend(rows.into_iter().map(|r| (QUEUED.to_owned(), r)));
            }
            flat.truncate(limit.unwrap_or(usize::MAX));
            let mut sections: Vec<(String, Vec<Row>)> = Vec::new();
            for (title, row) in flat {
                match sections.last_mut() {
                    Some((t, rows)) if *t == title => rows.push(row),
                    _ => sections.push((title, vec![row])),
                }
            }
            sections
        });
        // The header of the panel already says it.
        let alone = self.part == Part::Next && sections.len() == 1 && sections[0].0 != QUEUED;
        sections.into_iter().map(|(t, rows)| self.rows((!alone).then_some(t), rows, cx)).collect()
    }

    fn devices(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let (open, devices, playback) = (m.devices_open, m.devices.clone(), m.playback.clone());
        let full = devices_visible(m);
        let body = div()
            .w_full()
            .p(px(DEV_PAD))
            .bg(theme::bar())
            .flex()
            .flex_col()
            .child(
                // Every sheet of a phone looks the same and closes with a tap beside it.
                if super::room::phone() {
                    div().h(px(DEV_HEAD)).px(px(6.)).child(label("Devices", 18., FontWeight::BOLD, theme::text()))
                } else {
                    div().h(px(DEV_HEAD)).flex().items_center().justify_between().child(label("Devices", 13., FontWeight::BOLD, theme::text())).child(
                        icon_button("devices-close", "close").on_click(cx.listener(|this, _, _, cx| {
                            this.model.update(cx, |m, cx| {
                                m.close_devices();
                                cx.notify();
                            })
                        })),
                    )
                },
            )
            .children(devices.into_iter().enumerate().map(|(i, d)| {
                let target = d.id.clone();
                let here = playback.is_this_device(&d.name);
                let name = if here { if engine::mobile() { "This phone" } else { "This computer" }.to_owned() } else { d.name.clone() };
                // Spotify takes the player on a phone for a computer, because it is a web page.
                let kind = if here && engine::mobile() { "Phone".to_owned() } else { d.kind.clone() };
                div()
                    .id(("device", i))
                    .h(px(DEV_ROW))
                    .px(px(6.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .hot(theme::raised())
                    .child(super::icon("devices", 18., if d.active { theme::accent() } else { theme::text_2() }))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(label(name, 14., FontWeight::SEMIBOLD, if d.active { theme::accent() } else { theme::text() }))
                            .child(label(kind, 12., FontWeight::NORMAL, theme::text_2())),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.model.update(cx, |m, cx| {
                            m.request(Request::Transfer(target.clone()));
                            m.close_devices();
                            cx.notify();
                        })
                    }))
            }))
            .when(m.devices.is_empty(), |d| {
                let text = m.devices_error.clone().unwrap_or_else(|| "No other devices found".to_owned());
                d.child(div().h(px(DEV_ROW)).flex().flex_col().justify_center().child(label(
                    text,
                    13.,
                    FontWeight::NORMAL,
                    theme::text_2(),
                )))
            })
            .when(open, |d| {
                d.on_mouse_down_out(cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    this.model.update(cx, |m, cx| {
                        m.close_devices();
                        m.dismiss_at(e.position);
                        cx.notify();
                    })
                }))
            });
        let jam_h = self.model.read(cx).jam_h.clone();
        let body = body.children(super::jam::section(&self.model, jam_h, cx));
        super::library::rising("side-devices-h", open, full, body)
    }

    fn recent(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let rows: Vec<Row> = self.model.update(cx, |m, _| {
            let list = m.home.as_ref().map(|h| h.recent.clone()).unwrap_or_default();
            list.into_iter()
                .map(|r| Row { image: m.cover(r.track.cover.as_deref()), title: r.track.name.clone(), artist: r.track.artist_line(), uri: r.track.uri, time: String::new(), tap: Tap::Play })
                .collect()
        });
        if rows.is_empty() {
            return Vec::new();
        }
        vec![self.rows(None, rows, cx)]
    }
}

/// How far the light around the cover may reach past the player on a phone.
const GLOW_ROOM: f32 = 20.;

impl Side {
    fn card(&mut self, tab: SideTab, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let body = match tab {
            SideTab::Playing => self.playing(cx),
            SideTab::Queue => {
                let mut out = self.queue_sections(None, cx);
                if out.is_empty() {
                    let text = label(nothing_next(self.model.read(cx).plays_dj()), 14., FontWeight::NORMAL, theme::text_2());
                    out.push(div().pt(px(32.)).flex().justify_center().child(text).into_any_element());
                }
                out
            }
            SideTab::Recent => self.recent(cx),
        };
        let phone = super::room::phone();
        let head = (tab != SideTab::Playing && !phone)
            .then(|| div().relative().flex_none().flex().items_center().gap(px(8.)).child(self.tabs(window, cx)).child(Self::close_button("side-close", cx)));
        let glow = if tab == SideTab::Playing && !phone { self.glow(36., 30., cx) } else { None };
        let list = div().id("side-body").flex_1().min_h_0().overflow_y_scroll().children(super::touch::rides("side-body")).flex().flex_col().gap(px(8.)).when(phone, |d| d.mx(px(-GLOW_ROOM)).px(px(GLOW_ROOM))).children(body);
        let list = div().relative().flex_1().min_h_0().flex().flex_col().child(list);
        div()
            .relative()
            .map(|d| if phone { d.w_full() } else { d.w(px(SIDE_W - 2.)) })
            .debug_selector(|| "side-body".into())
            .h_full()
            .when(!phone, |d| d.p(px(16.)))
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(glow)
            .children(head)
            .child(super::menu::slide(list, ("side-in", tab as usize), self.came_from, 0.))
            .into_any_element()
    }
}

impl Side {
    /// The next songs, with the way they are mixed beside the header.
    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.held_gone.take_done();
        if self.held_gone.len() > 0 {
            window.request_animation_frame();
        }
        let (dj, drifts, mode, page) = {
            let m = self.model.read(cx);
            (m.plays_dj(), m.dial().is_some(), m.shuffle(), *m.history.current() == engine::nav::Route::NextUp)
        };
        // A page has its usual header. Beside a page the panel must not look like a second one.
        let size = if page { theme::skin().title } else { 18. };
        let how = if drifts { "Drift" } else if dj { "DJ X" } else if mode.mixes() { mode.name() } else { "" };
        let head = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .child(label("Next up", size, FontWeight::BOLD, theme::text()))
            .child(label(how, 13., FontWeight::NORMAL, theme::text_2()));
        let rows = self.queue_sections(None, cx);
        let empty = rows.is_empty().then(|| label(nothing_next(dj), 14., FontWeight::NORMAL, theme::text_2()).pt(px(8.)));
        let list = div().id("next-body").flex_1().min_h_0().overflow_y_scroll().children(super::touch::rides("next-body")).flex().flex_col().mx(px(-6.)).children(rows).children(empty.map(|e| div().px(px(6.)).child(e)));
        div().size_full().px(px(if page { super::room::page_x() } else { 20. })).pt(px(16.)).pb(px(8.)).flex().flex_col().gap(px(10.)).child(head).child(list).into_any_element()
    }
}

impl Render for Side {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.part {
            Part::Devices => return div().w_full().flex().flex_col().child(self.devices(cx)).into_any_element(),
            Part::Next => return self.next(window, cx),
            Part::Panel => {}
        }
        let (open, tab) = {
            let m = self.model.read(cx);
            (m.side_open, m.side_tab)
        };
        self.held_gone.take_done();
        if self.held_gone.len() > 0 {
            window.request_animation_frame();
        }
        if tab != self.last_tab {
            let at = |t: SideTab| TABS.iter().position(|(x, _)| *x == t).unwrap_or(0) as f32;
            self.came_from = 16. * (at(tab) - at(self.last_tab)).signum();
            self.last_tab = tab;
        }
        let card = self.shown.shows(open).then(|| self.card(tab, window, cx));
        if super::room::phone() {
            return div().size_full().children(card).into_any_element();
        }
        div()
            .h_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().child(super::library::drawer("side-w", open, SIDE_W, card)))
            .when(!super::layouts::floats(), |d| d.child(div().w_0().min_w_full().flex_none().when(open, |d| d.pr(px(EDGE))).flex().flex_col().child(self.devices(cx))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::player::Entity as Item;

    fn q(source: &str, uri: &str) -> QueueEntry {
        QueueEntry { uid: String::new(), source: source.into(), item: Item { uri: uri.into(), ..Default::default() } }
    }

    #[test]
    fn queue_groups_keep_first_seen_order() {
        let list = [q("queue", "a"), q("context", "b"), q("queue", "c"), q("autoplay", "d"), q("context", "e")];
        let g = group_queue(&list);
        let shape: Vec<_> = g.iter().map(|(t, l)| (*t, l.iter().map(|e| e.item.uri.as_str()).collect::<Vec<_>>())).collect();
        assert_eq!(shape, vec![("Next in queue", vec!["a", "c"]), ("Next from", vec!["b", "e"]), ("Next up", vec!["d"])]);
    }
}
