//! What a phone opens from below: the ways to mix, the sleep timer, the devices, the playlists for a song and everything else about it.
use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, Window, div, prelude::*};

use super::hand::GAP;
use super::player_bar::{Open, PlayerBar};
use super::room;
use super::shell::Shell;
use super::touch::Hot as _;
use super::zoom::px;
use super::{Ask, Model, icon, label, theme};

const ROW: f32 = 56.;

impl Shell {
    /// The sheet that is open, over everything else.
    pub(super) fn sheet_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !room::phone() {
            return None;
        }
        let (devices, add) = {
            let m = self.model.read(cx);
            (m.devices_open, m.add_open)
        };
        let open = self.bar.read(cx).open.filter(|_| !devices && !add);
        // Both of these come up and go down by themselves.
        let add_card = self.add_card(window, cx).into_any_element();
        let own = div().w_full().flex().flex_col().child(add_card).child(self.sheet.clone());
        let card = open.map(|what| {
            let body = self.bar.update(cx, |bar, cx| bar.sheet(what, cx));
            super::menu::slide(body, ("sheet-up", what as usize), 0., 40.)
        });
        let some = devices || add || open.is_some();
        let shade = some.then(|| {
            div().id("sheet-shade").debug_selector(|| "sheet-shade".into()).absolute().inset_0().occlude().bg(gpui::rgba(0x00000080)).on_click(cx.listener(|this, _, _, cx| this.close_sheet(cx)))
        });
        let space = room::now();
        let (_, right, _, left) = space.covered;
        let wide = (space.wide - left - right - 2. * GAP).min(460.);
        let place = div().absolute().left(px(left)).right(px(right)).bottom(px(space.low + GAP)).flex().justify_center().child(div().w(px(wide)).flex().flex_col().child(own).children(card));
        Some(div().absolute().inset_0().children(shade).child(place).into_any_element())
    }

    pub(super) fn close_sheet(&mut self, cx: &mut Context<Self>) {
        self.bar.update(cx, |bar, cx| bar.show(None, cx));
        self.model.update(cx, |m, cx| {
            m.add_open = false;
            m.close_devices();
            cx.notify();
        });
        cx.notify();
    }
}

fn row(id: &'static str, sign: &'static str, name: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .h(px(ROW))
        .flex_none()
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(16.))
        .rounded(px(14.))
        .cursor_pointer()
        .hot(theme::key())
        .child(icon(sign, 20., theme::soft()))
        .child(label(name, 15., FontWeight::SEMIBOLD, theme::text()))
}

impl PlayerBar {
    /// Opens one of the small menus, or closes the open one. On a phone the window draws it, so that has to hear of it.
    pub(super) fn show(&mut self, what: Option<Open>, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.open, what) != what && room::phone() {
            self.model.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    fn sheet(&mut self, what: Open, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let space = room::now();
        let (name, id, inside) = match what {
            Open::Shuffle => ("Shuffle", "ways", self.ways(cx)),
            Open::Sleep => ("Sleep timer", "sleep-card", self.sleep_rows(cx)),
            Open::More => ("This song", "more-card", self.about_song(cx)),
        };
        theme::docked(div(), 24.)
            .id("sheet-card")
            .debug_selector(move || id.into())
            .occlude()
            .w_full()
            .max_h(px((space.tall - space.covered.0 - space.low - 3. * GAP).max(160.)))
            .overflow_y_scroll()
            .children(super::touch::rides("sheet-card"))
            .p(px(12.))
            .flex()
            .flex_col()
            .child(label(name, 18., FontWeight::BOLD, theme::text()).flex_none().px(px(12.)).pt(px(8.)).pb(px(8.)))
            .children(inside)
    }

    fn about_song(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (artist, album, listed, jam, live) = {
            let m = self.model.read(cx);
            let song = m.front();
            let route = |uri: Option<&str>| uri.and_then(engine::nav::Route::from_uri);
            let signed_in = m.signed_in();
            (route(song.and_then(|s| s.artist_uri())), route(song.and_then(|s| s.album_uri())), signed_in && song.is_some() && !m.plays_files(), signed_in && !m.plays_files(), m.jam_live())
        };
        let run = |act: Box<dyn Fn(&mut Model)>| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.open = None;
                this.act(cx, |m| act(m));
                cx.notify();
            })
        };
        let lead = |route: engine::nav::Route| -> Box<dyn Fn(&mut Model)> {
            Box::new(move |m| {
                m.close_side();
                m.go_to = Some(route.clone());
            })
        };
        let add = listed.then(|| row("more-add", "plus", "Add to playlist").on_click(run(Box::new(|m| m.add_open = true))));
        let artist = artist.map(|r| row("more-artist", "artist", "Go to artist").on_click(run(lead(r))));
        let album = album.map(|r| row("more-album", "disc", "Go to album").on_click(run(lead(r))));
        let jam = jam.then(|| row("more-jam", "invite", if live { "Your Jam" } else { "Start a Jam" }).on_click(run(Box::new(Model::open_jam))));
        let equalizer = row("more-equalizer", "equalizer", "Equalizer").on_click(run(Box::new(|m| {
            m.close_side();
            m.ask(Ask::Equalizer);
        })));
        [add, artist, album, jam, Some(equalizer)].into_iter().flatten().map(IntoElement::into_any_element).collect()
    }
}
