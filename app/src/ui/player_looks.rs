//! How the player looks in each layout on a computer. The buttons are the same everywhere, only their places change.
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, deferred, div, prelude::*, relative};

use super::layouts::BarStyle;
use super::player_bar::{BAR_H, Open, PlayerBar, measure, title_size};
use super::touch::Hot as _;
use super::zoom::px;
use super::theme::corner;
use super::{Model, art, icon, label, theme};
use engine::nav::Route;
use engine::player::Repeat;
use engine::state::fmt_time;

const UNDO_FOR: Duration = Duration::from_secs(5);
/// Below this width the volume is only a button.
const ROOMY: f32 = 720.;

/// How big the words beside a cover are.
#[derive(Clone, Copy)]
enum Words {
    Row,
    Big(f32),
}

impl PlayerBar {
    pub(super) fn look(&mut self, style: BarStyle, tall: f32, cx: &mut Context<Self>) -> AnyElement {
        match style {
            BarStyle::Pill | BarStyle::Card | BarStyle::Docked => self.wide(style, cx),
            BarStyle::Column => self.column(tall, cx),
            BarStyle::Block => self.block(cx),
        }
    }

    fn cover(&mut self, size: f32, cx: &mut Context<Self>) -> AnyElement {
        let from = if size > 64. { "large" } else { "default" };
        let cover = self.model.update(cx, |m, _| {
            let url = m.front().and_then(|i| i.cover(from)).map(str::to_owned);
            m.cover(url.as_deref())
        });
        art(cover, px(size), false)
    }

    /// The name and the artists, which lead to their pages.
    fn names(&self, words: Words, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let Some(item) = m.front().cloned() else { return div().into_any_element() };
        let elsewhere = m.remote.as_ref().filter(|r| !m.playback.is_this_device(&r.device)).map(|r| label(format!("Playing on {}", r.device), 12., FontWeight::SEMIBOLD, theme::accent()));
        let link = |id: &'static str, el: gpui::Div, uri: Option<&str>| {
            let route = uri.and_then(Route::from_uri);
            el.id(id).when_some(route, |d, r| {
                d.cursor_pointer().hover(|s| s.underline()).on_click(cx.listener(move |this, _, _, cx| {
                    let r = r.clone();
                    this.act(cx, |m| m.go_to = Some(r));
                }))
            })
        };
        let (big, small) = match words {
            Words::Row => (title_size(item.name()), if item.artists().len() > 32 { 12. } else { 13. }),
            Words::Big(size) => (size, (size * 0.55).max(13.)),
        };
        let title = label(item.name().to_owned(), big, FontWeight::BOLD, theme::text()).truncate();
        let artists = label(item.artists(), small, FontWeight::NORMAL, theme::text_2()).truncate();
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .min_w_0()
            .line_height(relative(1.2))
            .child(link("bar-title", title, item.album_uri()))
            .child(link("bar-artist", artists, item.artist_uri()))
            .children(elsewhere)
            .into_any_element()
    }

    /// The heart. Right after it was pressed there is a way back beside it.
    fn like(&self, undo: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = &self.model.read(cx).playback;
        let (saved, uri) = p.saved.zip(p.uri().map(str::to_owned)).filter(|_| p.signed_in == Some(true) && !self.model.read(cx).plays_files())?;
        let undo_uri = uri.clone();
        let can_undo = undo && saved && self.undo.as_ref().is_some_and(|(at, u)| *u == uri && at.elapsed() < UNDO_FOR);
        let ink = if saved { theme::accent() } else { theme::text_2() };
        let heart = Self::button("like", if saved { "liked" } else { "like" }, 22., ink).on_click(cx.listener(move |this, e, _, cx| {
            if this.model.update(cx, |m, _| m.just_dismissed(e)) {
                return;
            }
            let uri = uri.clone();
            if !saved {
                this.undo = Some((Instant::now(), uri.clone()));
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(UNDO_FOR).await;
                    this.update(cx, |_, cx| cx.notify()).ok();
                })
                .detach();
            }
            this.act(cx, |m| {
                if saved {
                    m.add_open = !m.add_open;
                } else {
                    m.set_saved(uri, true);
                }
            });
        }));
        let back = can_undo.then(|| {
            let pill = div()
                .id("like-undo")
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded_full()
                .bg(theme::raised())
                .hot(theme::selected())
                .cursor_pointer()
                .child(label("Undo", 12., FontWeight::SEMIBOLD, theme::text()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.undo = None;
                    let uri = undo_uri.clone();
                    this.act(cx, |m| {
                        m.set_saved(uri, false);
                        m.add_open = false;
                    });
                }));
            super::menu::reveal(pill, "like-undo-in", 0.)
        });
        Some(div().flex().flex_none().items_center().gap(px(8.)).child(heart).children(back).into_any_element())
    }

    /// Where the song comes from. Your own files have no sign.
    pub(super) fn source(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let m = self.model.read(cx);
        let uri = m.front().map(|i| i.uri.as_str()).or_else(|| m.signed_in().then_some(super::SPOTIFY))?;
        (uri == super::SPOTIFY || uri.starts_with("spotify:")).then(|| super::spotify_sign("song-source", uri).into_any_element())
    }

    /// Shuffle, back, play, next and repeat. Spotify's DJ allows neither shuffle nor repeat.
    fn controls_row(&self, gap: f32, play: f32, cx: &mut Context<Self>) -> gpui::Div {
        let (repeat, dj) = (self.model.read(cx).playback.repeat, self.model.read(cx).plays_dj());
        let still = |id: &'static str, name: &'static str| {
            div().id(id).size(px(32.)).flex().items_center().justify_center().opacity(0.4).child(icon(name, 18., theme::text_2())).tooltip(super::tip("Not with DJ X")).into_any_element()
        };
        let mix = if dj { still("shuffle", "shuffle") } else { self.shuffle_button(32., "shuffle", cx).into_any_element() };
        let ink = if repeat == Repeat::Off { theme::text_2() } else { theme::accent() };
        let again = if dj {
            still("repeat", "repeat")
        } else {
            Self::button("repeat", if repeat == Repeat::Track { "repeat-one" } else { "repeat" }, 18., ink)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.act(cx, |m| {
                        let cmds = m.playback.cycle_repeat();
                        m.send(cmds);
                    })
                }))
                .into_any_element()
        };
        div().flex().items_center().justify_center().gap(px(gap)).child(mix).child(Self::prev(cx)).child(self.play_of(play, cx)).child(Self::next(cx)).child(again)
    }

    fn time_row(&self, cx: &mut Context<Self>) -> gpui::Div {
        let (at, long) = (self.position(cx), self.model.read(cx).front_long());
        let has = self.model.read(cx).front().is_some();
        let time = |ms: f64| div().text_size(super::zoom::letters(12.)).text_color(theme::soft()).child(if has { fmt_time(ms) } else { String::new() });
        div().w_full().flex().items_center().gap(px(10.)).child(time(at)).child(self.seek(cx).flex_1()).child(time(long))
    }

    /// Lets Spotify's DJ go on to its next genre.
    pub(super) fn dj_button(&self, wide: f32, id: &'static str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = self.model.read(cx);
        let busy = m.switching_genre();
        m.plays_dj().then(|| {
            let (fill, ink) = (theme::dj(), theme::bright());
            div()
                .id("dj-switch")
                .debug_selector(move || id.into())
                .size(px(wide))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(fill)
                .cursor_pointer()
                .hot(theme::mix(fill, ink, 0.18))
                .when(busy, |d| d.opacity(0.5))
                .tooltip(super::tip(if busy { "Finding the next genre" } else { "Switch genre" }))
                .child(icon("disc", wide * 0.6, ink))
                .on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::switch_genre)))
                .into_any_element()
        })
    }

    fn queue_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.model.read(cx).next_shown();
        Self::button("bar-queue", "queue", 18., if on { theme::accent() } else { theme::text_2() })
            .debug_selector(|| "bar-queue".into())
            .when(!on, |d| d.tooltip(super::tip("Next up")))
            .on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::toggle_next)))
    }

    fn lyrics_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on = *self.model.read(cx).history.current() == Route::Lyrics;
        Self::button("lyrics", "lyrics", 18., if on { theme::accent() } else { theme::text_2() })
            .debug_selector(|| "bar-lyrics".into())
            .when(!on, |d| d.tooltip(super::tip("Lyrics")))
            .on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::toggle_lyrics)))
    }

    fn devices_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let on = m.remote.is_some() || m.devices_open;
        Self::button("devices", "devices", 18., if on { theme::accent() } else { theme::text_2() })
            .debug_selector(|| "devices".into())
            .when(!on, |d| d.tooltip(super::tip("Devices")))
            .on_click(cx.listener(|this, e, _, cx| {
                this.model.update(cx, |m, cx| {
                    if !m.just_dismissed(e) {
                        m.toggle_devices();
                        cx.notify();
                    }
                })
            }))
    }

    /// The volume, and everything that is not needed for every song.
    fn sound(&mut self, roomy: bool, line: f32, cx: &mut Context<Self>) -> gpui::Div {
        // A timer that runs has to be seen.
        let sleeps = self.model.read(cx).sleep.is_some() && self.open != Some(Open::More);
        let sleep = (sleeps || self.open == Some(Open::Sleep)).then(|| self.sleep_button(roomy, cx));
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .children(sleep)
            .child(self.mute(cx))
            .when(roomy, |d| d.child(self.volume(cx).debug_selector(|| "bar-volume".into()).w(px(line)).mx(px(6.))))
            .child(self.more_button(cx))
    }

    fn wide(&mut self, style: BarStyle, cx: &mut Context<Self>) -> AnyElement {
        let has_song = self.model.read(cx).front().is_some();
        let mut left = div().flex_grow(1.).flex_basis(px(0.)).min_w_0().flex().items_center().gap(px(12.));
        if has_song {
            let cover = div().id("bar-cover").debug_selector(|| "bar-cover".into()).flex_none().cursor_pointer().child(self.cover(52., cx)).on_click(cx.listener(|this, _, _, cx| this.act(cx, Model::show_song)));
            left = left.child(cover).child(self.names(Words::Row, cx)).children(self.like(true, cx)).children(self.source(cx));
        } else if self.model.read(cx).dj_talks() {
            left = left.child(self.dj_words(cx));
        }
        let width = super::zoom::unpx(self.room.get().size.width);
        let roomy = width == 0. || width >= ROOMY;
        let jam = super::jam::bar_pill(&self.model, cx);
        let right = div()
            .flex_grow(1.)
            .flex_basis(px(0.))
            .flex()
            .justify_end()
            .items_center()
            .gap(px(4.))
            .children(jam)
            .children(self.dj_button(32., "dj-switch", cx).map(|b| div().pr(px(4.)).child(b)))
            .child(self.queue_button(cx))
            .child(self.devices_button(cx))
            .child(self.sound(roomy, 84., cx));
        let middle = div()
            .flex_grow(1.5)
            .flex_basis(px(0.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.))
            .child(self.controls_row(12., 40., cx))
            .child(self.time_row(cx));
        let bar = match style {
            BarStyle::Pill => theme::floating(div(), BAR_H / 2.).pl(px(18.)),
            BarStyle::Docked => div().bg(theme::panel()).border_t_1().border_color(theme::line()).pl(px(16.)),
            _ => theme::floating(div(), 24.).pl(px(16.)),
        };
        bar.id("bar")
            .h(px(BAR_H))
            .flex_none()
            .w_full()
            .pr(px(18.))
            .flex()
            .items_center()
            .gap(px(24.))
            .relative()
            .child(measure(&self.room))
            .child(left)
            .child(middle)
            .child(right)
            .into_any_element()
    }

    /// While the DJ talks there is no song to show.
    fn dj_words(&self, _: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(super::dj::tile(52.))
            .child(label("DJ X", 16., FontWeight::BOLD, theme::text()))
            .into_any_element()
    }

    /// Stage: everything below each other, with a cover as big as the window lets it be.
    fn column(&mut self, tall: f32, cx: &mut Context<Self>) -> AnyElement {
        const AROUND: f32 = 40.;
        let wide = super::zoom::unpx(self.room.get().size.width).max(280.) - 2. * AROUND;
        // The words, the line, the buttons and the space between them.
        let cover = wide.min(tall - 330.).clamp(120., 420.);
        let has_song = self.model.read(cx).front().is_some();
        let picture = if has_song || !self.model.read(cx).dj_talks() { self.cover(cover, cx) } else { super::dj::tile(cover) };
        let words = if has_song { self.names(Words::Big(26.), cx) } else { label(if self.model.read(cx).dj_talks() { "DJ X" } else { "Nothing is playing" }, 26., FontWeight::BOLD, theme::text()).into_any_element() };
        let low = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .child(div().flex().items_center().gap(px(4.)).children(self.dj_button(32., "dj-switch", cx)).child(self.lyrics_button(cx)).child(self.devices_button(cx)).children(super::jam::bar_pill(&self.model, cx)))
            .child(self.sound(true, 108., cx));
        div()
            .size_full()
            .relative()
            .px(px(AROUND))
            .pb(px(28.))
            .flex()
            .flex_col()
            .child(measure(&self.room))
            .child(div().flex_1())
            .child(div().w_full().flex().justify_center().child(div().shadow(vec![theme::drop_shadow(0.3, 18., 44.)]).rounded(px(corner(cover))).child(picture)))
            .child(div().h(px(18.)))
            .child(div().w_full().flex().items_center().justify_between().gap(px(12.)).child(words).child(div().flex().flex_none().items_center().gap(px(8.)).children(self.like(false, cx)).children(self.source(cx))))
            .child(div().pt(px(18.)).child(self.time_row(cx)))
            .child(div().pt(px(14.)).child(self.controls_row(20., 60., cx)))
            .child(div().flex_1())
            .child(low)
            .into_any_element()
    }

    /// Tiles: a block with two rows of buttons.
    fn block(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let has_song = self.model.read(cx).front().is_some();
        let head = if has_song {
            div().w_full().flex().items_center().gap(px(14.)).child(self.cover(72., cx)).child(div().flex_1().min_w_0().child(self.names(Words::Big(18.), cx))).children(self.like(false, cx)).children(self.source(cx))
        } else if self.model.read(cx).dj_talks() {
            div().h(px(72.)).flex().items_center().child(self.dj_words(cx))
        } else {
            div().h(px(72.)).flex().items_center().child(label("Nothing is playing", 16., FontWeight::BOLD, theme::text()))
        };
        let low = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .child(div().flex().items_center().gap(px(4.)).children(self.dj_button(32., "dj-switch", cx)).child(self.lyrics_button(cx)).child(self.devices_button(cx)))
            .child(self.sound(true, 88., cx));
        theme::pane(div(), 18.)
            .size_full()
            .p(px(16.))
            .flex()
            .flex_col()
            .justify_between()
            .child(head)
            .child(self.time_row(cx))
            .child(self.controls_row(16., 48., cx))
            .child(low)
            .into_any_element()
    }

    /// The view with only the song, for the whole window.
    pub(super) fn alone(&mut self, room: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let cover = (room.1 - 220.).min(room.0 * 0.4).clamp(200., 640.);
        let next = self.model.read(cx).next_up().first().map(|q| (q.item.name().to_owned(), q.item.artists())).filter(|(name, _)| !name.is_empty());
        let picture = self.cover(cover, cx);
        let words = if self.model.read(cx).front().is_some() { self.names(Words::Big(44.), cx) } else { label("Nothing is playing", 34., FontWeight::BOLD, theme::text()).into_any_element() };
        let low = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .child(div().flex().items_center().gap(px(4.)).children(self.dj_button(32., "dj-switch", cx)).child(self.lyrics_button(cx)).child(self.devices_button(cx)))
            .child(self.sound(true, 140., cx));
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(80.))
            .child(div().flex_none().shadow(vec![theme::drop_shadow(0.36, 24., 60.)]).rounded(px(corner(cover))).child(picture))
            .child(
                div()
                    .w(px((room.0 * 0.36).clamp(320., 480.)))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(22.))
                    .child(div().flex().items_end().justify_between().gap(px(12.)).child(words).child(div().flex().flex_none().items_center().gap(px(8.)).children(self.like(false, cx)).children(self.source(cx))))
                    .child(self.time_row(cx))
                    .child(self.controls_row(24., 72., cx))
                    .child(low)
                    .children(next.map(|(name, by)| label(format!("Next: {name}, {by}"), 14., FontWeight::NORMAL, theme::soft()).truncate())),
            )
            .into_any_element()
    }

    fn more_button(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let open = self.open == Some(Open::More);
        let button = Self::button("more", "dots", 18., if open { theme::accent() } else { theme::text_2() })
            .debug_selector(|| "more".into())
            .when(!open, |d| d.tooltip(super::tip("More")))
            .on_click(cx.listener(|this, e, _, cx| this.toggle_open(Open::More, e, cx)));
        let card = open.then(|| {
            let row = |id: &'static str, sign: &'static str, name: &'static str| {
                div()
                    .id(id)
                    .debug_selector(move || id.into())
                    .h(px(44.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .rounded(px(12.))
                    .cursor_pointer()
                    .hot(theme::key())
                    .child(icon(sign, 18., theme::soft()))
                    .child(label(name, 14., FontWeight::SEMIBOLD, theme::text()))
            };
            let run = |act: fn(&mut Model)| {
                cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut Context<Self>| {
                    this.open = None;
                    this.act(cx, act);
                    cx.notify();
                })
            };
            let live = self.model.read(cx).jam_live();
            let jam = self.model.read(cx).signed_in().then(|| row("more-jam", "invite", if live { "Your Jam" } else { "Start a Jam" }).on_click(run(Model::open_jam)));
            let card = theme::floating(div(), 20.)
                .debug_selector(|| "more-card".into())
                .occlude()
                .w(px(224.))
                .p(px(8.))
                .flex()
                .flex_col()
                .child(row("more-lyrics", "lyrics", "Lyrics").on_click(run(Model::toggle_lyrics)))
                .child(row("more-sleep", "moon", "Sleep timer").on_click(cx.listener(|this, _, _, cx| {
                    this.open = Some(Open::Sleep);
                    cx.notify();
                })))
                .children(jam)
                .child(row("more-equalizer", "equalizer", "Equalizer").on_click(run(|m| m.ask(super::Ask::Equalizer))))
                .child(row("more-full", "full", "Full screen").on_click(run(|m| m.ask(super::Ask::FullScreen))))
                .on_mouse_down_out(cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| this.close_open(e.position, cx)));
            deferred(div().absolute().bottom(px(52.)).right(px(-6.)).child(super::menu::reveal(card, "more-in", 8.))).with_priority(1)
        });
        div().relative().flex_none().child(button).children(card)
    }
}
