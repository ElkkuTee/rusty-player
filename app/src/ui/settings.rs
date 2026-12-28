use gpui::{AnimationExt, AnyElement, Context, FontWeight, IntoElement, ParentElement, SharedString, SpringAnimation, SpringConfig, Styled, Window, div, prelude::*};

use super::shell::Shell;
use super::zoom::px;
use super::{icon, label, theme};
use super::touch::Hot as _;
use crate::backend::Msg;
use crate::look::{MINI_SIZE, MINI_SOLID, MiniStyle, POPUP_SECONDS, Place, PopupStyle};
use crate::setup::Step;
use crate::store::{CACHES, Prefs};

pub(super) type Edit = fn(&mut Prefs);

const GLIDE: SpringConfig = SpringConfig::new(420., 36., 1.);
const TAB_H: f32 = 44.;
const TAB_GAP: f32 = 4.;
const TABS_W: f32 = 204.;
const TAB_W: f32 = 104.;
const TAB_NAMED: f32 = 72.;
const BESIDE: f32 = 760.;
const SEGMENT_H: f32 = 32.;
const WIDEST: f32 = 780.;
const STEP: f32 = 5.;

#[cfg(not(target_os = "macos"))]
const START_LABEL: &str = "Open when Windows starts";
#[cfg(target_os = "macos")]
const START_LABEL: &str = "Open when you log in";
#[cfg(not(target_os = "macos"))]
const STARTUP_FAILED: &str = "Could not change the Windows startup setting";
#[cfg(target_os = "macos")]
const STARTUP_FAILED: &str = "Could not change the login item";
#[cfg(not(target_os = "macos"))]
const TRAY_LABEL: &str = "Keep running in the tray when closed";
#[cfg(target_os = "macos")]
const TRAY_LABEL: &str = "Keep running in the menu bar when closed";

const ABOUT: &str = concat!("Rusty Player ", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Look,
    Popups,
    General,
    Keybinds,
    Sound,
    Connection,
}

impl Tab {
    fn all() -> impl Iterator<Item = Tab> {
        [Tab::Look, Tab::Popups, Tab::General, Tab::Keybinds, Tab::Sound, Tab::Connection].into_iter().filter(|t| match t {
            Tab::Popups | Tab::Keybinds => !crate::mobile(),
            Tab::Sound => crate::mobile() || crate::effects::available(),
            _ => true,
        })
    }

    fn look(self) -> (&'static str, &'static str) {
        match self {
            Tab::Look => ("Look", "palette"),
            Tab::Popups => ("Popups", "overlay"),
            Tab::General => ("General", "sliders"),
            Tab::Keybinds => ("Keybinds", "keyboard"),
            Tab::Sound => ("Sound", "equalizer"),
            Tab::Connection => ("Connection", "link"),
        }
    }
}

fn part_of(now: f32, (least, most): (u16, u16)) -> f32 {
    (now - f32::from(least)) / f32::from(most - least)
}

fn within(to: f32, (least, most): (u16, u16)) -> u16 {
    ((f32::from(least) + to * f32::from(most - least)) / STEP).round() as u16 * STEP as u16
}

pub(super) fn glass_card() -> gpui::Div {
    theme::liquid(div(), 28.).flex().flex_col()
}

pub(super) fn row(name: impl Into<SharedString>) -> gpui::Div {
    div()
        .min_h(px(46.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(if super::room::phone() { 12. } else { 24. }))
        .child(label(name, 15., FontWeight::NORMAL, theme::text()).map(|d| if super::room::phone() { d.min_w_0() } else { d.flex_none() }))
}

/// The space beside the rows of a card.
pub(super) fn card_x() -> f32 {
    if super::room::phone() { 16. } else { 24. }
}

pub(super) fn group(name: &'static str, rows: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    glass_card()
        .px(px(card_x()))
        .pt(px(16.))
        .pb(px(8.))
        .child(label(name, 17., FontWeight::BOLD, theme::text()).pb(px(4.)))
        .children(rows)
        .into_any_element()
}

pub(super) fn chip(id: impl Into<gpui::ElementId>, name: SharedString, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(38.))
        .px(px(16.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(19.))
        .cursor_pointer()
        .bg(if on { theme::accent() } else { theme::key() })
        .when(!on, |d| d.hot(theme::track()))
        .child(label(name, 14., FontWeight::SEMIBOLD, if on { theme::on_accent() } else { theme::text() }))
}

impl Shell {
    pub(super) fn edit_prefs(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Prefs)) {
        self.model.update(cx, |m, cx| {
            let before = m.prefs.clone();
            edit(&mut m.prefs);
            m.prefs.save();
            if m.prefs.start_with_windows != before.start_with_windows && !crate::system::set(m.prefs.start_with_windows) {
                m.prefs.start_with_windows = before.start_with_windows;
                m.prefs.save();
                m.handle(Msg::Notice(STARTUP_FAILED.into()), cx);
            }
            if m.prefs.auto_update && !before.auto_update {
                m.get_update(false);
            }
            if m.prefs.cache() != before.cache() {
                m.handle(Msg::Notice("The new cache size applies after Rusty Player restarts".into()), cx);
            }
            cx.notify();
        });
        self.match_look(cx);
        cx.notify();
    }

    pub(super) fn open_settings(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        self.main_scroll.set_offset(Default::default());
        self.close_look_page(cx);
        self.model.update(cx, |m, cx| {
            m.settings_tab = tab;
            m.space = Default::default();
            cx.notify();
        });
    }

    pub(super) fn switch_row(&mut self, id: &'static str, text: &'static str, on: bool, edit: Edit, cx: &mut Context<Self>) -> AnyElement {
        row(text).child(super::switch(id, on).debug_selector(move || id.into()).on_click(cx.listener(move |this, _, _, cx| this.edit_prefs(cx, edit)))).into_any_element()
    }

    pub(super) fn pick_row<T: Copy + 'static>(&mut self, id: &'static str, text: &'static str, options: Vec<(SharedString, bool, T)>, edit: fn(&mut Prefs, T), cx: &mut Context<Self>) -> AnyElement {
        let at = options.iter().position(|(_, on, _)| *on).unwrap_or(0);
        // The name keeps its place on one line.
        let wide = if super::room::phone() { 58. } else { 72. };
        let glider = div()
            .absolute()
            .top(px(3.))
            .w(px(wide))
            .h(px(SEGMENT_H))
            .rounded(px(SEGMENT_H / 2.))
            .bg(theme::accent())
            .with_spring((id, options.len()), SpringAnimation::new(GLIDE).to(px(3. + wide * at as f32)), |el, x| el.left(x));
        let segments = options.into_iter().enumerate().map(|(i, (name, on, value))| {
            div()
                .id((id, i))
                .w(px(wide))
                .h(px(SEGMENT_H))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(SEGMENT_H / 2.))
                .cursor_pointer()
                .child(label(name, 13., FontWeight::SEMIBOLD, if on { theme::on_accent() } else { theme::text() }))
                .on_click(cx.listener(move |this, _, _, cx| this.edit_prefs(cx, |p| edit(p, value))))
        });
        row(text)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .p(px(3.))
                    .rounded(px(SEGMENT_H / 2. + 3.))
                    .bg(theme::well())
                    .child(glider)
                    .children(segments),
            )
            .into_any_element()
    }

    fn place_row(&mut self, now: Place, cx: &mut Context<Self>) -> AnyElement {
        let spots = Place::ALL.iter().enumerate().map(|(i, &place)| {
            let (across, down) = match place {
                Place::TopLeft => (0., 0.),
                Place::TopMiddle => (1., 0.),
                Place::TopRight => (2., 0.),
                Place::BottomLeft => (0., 1.),
                Place::BottomMiddle => (1., 1.),
                Place::BottomRight => (2., 1.),
            };
            div()
                .id(("popup-place", i))
                .absolute()
                .left(px(4. + across * 46.))
                .top(px(4. + down * 46.))
                .w(px(44.))
                .h(px(30.))
                .p(px(4.))
                .cursor_pointer()
                .tooltip(super::tip(place.name()))
                .child(div().size_full().rounded(px(8.)).map(|d| if place == now { d.bg(theme::accent()) } else { d.bg(theme::key()).hover(|s| s.bg(theme::track())) }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.edit_prefs(cx, |p| p.popup.place = place);
                    this.try_popup(cx);
                }))
        });
        let screen = div().relative().flex_none().w(px(144.)).h(px(84.)).my(px(6.)).rounded(px(14.)).bg(theme::well()).children(spots);
        row("Place on the screen").child(screen).into_any_element()
    }

    fn try_popup(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            m.tell(super::popup::Say::Test);
            cx.notify();
        });
    }

    fn popups_tab(&mut self, p: &Prefs, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut popup = vec![
            self.switch_row("set-notify", "Show each new song", p.notify_track_change, |p| p.notify_track_change = !p.notify_track_change, cx),
        ];
        if p.notify_track_change {
            let styles = PopupStyle::ALL.iter().map(|&s| (s.name().into(), s == p.popup.style, s)).collect();
            let long = POPUP_SECONDS.iter().map(|&s| (format!("{s} s").into(), s == p.popup.seconds(), s)).collect();
            popup.push(self.pick_row("popup-style", "Style", styles, |p, s| p.popup.style = s, cx));
            popup.push(self.pick_row("popup-long", "Stays for", long, |p, s| p.popup.seconds = s, cx));
            popup.push(self.place_row(p.popup.place, cx));
            let show = super::setup::quiet_button("popup-try", "Show one").debug_selector(|| "popup-try".into()).self_center().on_click(cx.listener(|this, _, _, cx| this.try_popup(cx)));
            popup.push(row("Try it").child(show).into_any_element());
            popup.push(label("It stays away while this app is in front or something fills the screen.", 13., FontWeight::NORMAL, theme::text_2()).pb(px(10.)).into_any_element());
        }
        let mut mini = vec![self.switch_row("set-overlay", "Show above other windows", p.overlay, |p| p.overlay = !p.overlay, cx)];
        if p.overlay {
            let m = &p.mini;
            let styles = MiniStyle::ALL.iter().map(|&s| (s.name().into(), s == m.style, s)).collect();
            mini.push(self.pick_row("mini-style", "Style", styles, |p, s| p.mini.style = s, cx));
            mini.push(self.slide_row("mini-size", "Size", part_of(m.size() * 100., MINI_SIZE), format!("{:.0}%", m.size() * 100.), |p, to| p.mini.size_pct = within(to, MINI_SIZE), cx));
            mini.push(self.slide_row("mini-solid", "Opacity", part_of(m.solid() * 100., MINI_SOLID), format!("{:.0}%", m.solid() * 100.), |p, to| p.mini.solid_pct = within(to, MINI_SOLID), cx));
            let shows: [(&str, bool, Edit); 3] = [
                ("Time", m.time, |p| p.mini.time = !p.mini.time),
                ("Volume", m.volume, |p| p.mini.volume = !p.mini.volume),
                ("Like", m.like, |p| p.mini.like = !p.mini.like),
            ];
            let chips = shows.into_iter().enumerate().map(|(i, (name, on, edit))| chip(("mini-shows", i), name.into(), on).on_click(cx.listener(move |this, _, _, cx| this.edit_prefs(cx, edit))));
            mini.push(row("Shows").child(div().flex().flex_none().gap(px(8.)).children(chips)).into_any_element());
            mini.push(self.switch_row("mini-open", "Keep the buttons in view", m.stay_open, |p| p.mini.stay_open = !p.mini.stay_open, cx));
        }
        vec![group("Popup", popup), group("Mini player", mini)]
    }

    fn tab_list(&self, open: Tab, across: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let at = Tab::all().position(|t| t == open).unwrap_or(0) as f32;
        let many = Tab::all().count() as f32;
        let wide = ((self.main_w - 2. * super::room::page_x() - TAB_GAP * (many - 1.)) / many).min(TAB_W);
        let named = !across || wide >= super::zoom::unpx(super::zoom::letters(TAB_NAMED));
        let step = if across { wide } else { TAB_H } + TAB_GAP;
        let glider = div()
            .absolute()
            .top_0()
            .left_0()
            .when(across, |d| d.w(px(wide)))
            .when(!across, |d| d.w_full())
            .h(px(TAB_H))
            .rounded(px(TAB_H / 2.))
            .bg(theme::key())
            .shadow(vec![theme::rim(0.18)])
            .with_spring(("settings-glide", usize::from(across)), SpringAnimation::new(GLIDE).to(px(at * step)), move |el, to| if across { el.left(to) } else { el.top(to) });
        let tabs = Tab::all().enumerate().map(|(i, tab)| {
            let (name, picture) = tab.look();
            let ink = if tab == open { theme::text() } else { theme::soft() };
            div()
                .id(("settings-tab", i))
                .relative()
                .h(px(TAB_H))
                .flex()
                .items_center()
                .rounded(px(TAB_H / 2.))
                .cursor_pointer()
                .when(across, |d| d.w(px(wide)).justify_center())
                .when(tab != open, |d| d.hot(theme::line()))
                .when(!named, |d| d.tooltip(super::tip(name)).child(icon(picture, 18., ink)))
                .when(!across, |d| d.px(px(16.)).gap(px(12.)).child(icon(picture, 18., ink)))
                .when(named, |d| d.child(label(name, if across { 13. } else { 15. }, FontWeight::SEMIBOLD, ink)))
                .on_click(cx.listener(move |this, _, _, cx| this.open_settings(tab, cx)))
        });
        div().debug_selector(|| "settings-tabs".into()).relative().flex().when(!across, |d| d.flex_col()).gap(px(TAB_GAP)).child(glider).children(tabs)
    }

    fn general(&mut self, p: &Prefs, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let cache = CACHES.iter().map(|&c| (format!("{} GB", c / 1024).into(), p.cache() == c, c)).collect();
        let display = [self.switch_row("set-keys", "Show shortcuts in menus", !p.hide_shortcuts, |p| p.hide_shortcuts = !p.hide_shortcuts, cx)];
        let window = [
            self.switch_row("set-start", START_LABEL, p.start_with_windows, |p| p.start_with_windows = !p.start_with_windows, cx),
            self.switch_row("set-tray", TRAY_LABEL, p.close_to_tray, |p| p.close_to_tray = !p.close_to_tray, cx),
        ];
        let storage = [self.pick_row("set-cache", "Audio cache size", cache, |p, c| p.cache_mb = c, cx)];
        let licences = super::setup::quiet_button("set-licences", "Show").self_center().on_click(cx.listener(|this, _, _, cx| {
            if let Err(e) = crate::system::show_licences(cx) {
                this.model.update(cx, |m, cx| m.show_notice(format!("Could not open the licences: {e}"), cx));
            }
        }));
        let about = [row("Licences of the software inside").child(licences).into_any_element()];
        if crate::mobile() {
            let device = self.device_groups(p, cx);
            return device.into_iter().chain([self.updates_group(p, cx), group(ABOUT, about)]).collect();
        }
        vec![group("Display", display), group("Startup and window", window), group("Storage", storage), self.updates_group(p, cx), group(ABOUT, about)]
    }

    pub(super) fn settings_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (p, open) = {
            let m = self.model.read(cx);
            (m.prefs.clone(), m.settings_tab)
        };
        // Similar songs come from Spotify.
        let similar = self.model.read(cx).signed_in().then(|| {
            let turn = |p: &mut Prefs| {
                p.autoplay_off = !p.autoplay_off;
                p.radio_asked = false;
            };
            self.switch_row("set-autoplay", if crate::mobile() { "Play more by the same artist" } else { "Autoplay similar songs" }, !p.autoplay_off, turn, cx)
        });
        let cards = match open {
            Tab::Look => self.look_tab(&p, cx),
            Tab::Popups => self.popups_tab(&p, cx),
            Tab::General => self.general(&p, cx).into_iter().chain(similar.filter(|_| Tab::all().all(|t| t != Tab::Sound)).map(|on| group("Playback", [on]))).collect(),
            Tab::Keybinds => {
                let show = super::setup::quiet_button("set-shortcuts", "Show").self_center().on_click(cx.listener(|this, _, window, cx| this.toggle_keys(window, cx)));
                vec![self.keybinds_section(cx), group("Inside the app", [row("Shortcuts that work while this window is open").child(show).into_any_element()])]
            }
            Tab::Sound => {
                [self.equalizer_section(window, cx)].into_iter().chain(similar.map(|on| group("Playback", [on]))).collect()
            }
            Tab::Connection if self.model.read(cx).door() == super::setup::Door::App && self.model.read(cx).open_step().is_some() => {
                let go = super::setup::button("set-spotify", "Sign in", true).self_center().on_click(cx.listener(|this, _, _, cx| {
                    this.model.update(cx, |m, cx| {
                        m.begin_spotify();
                        m.go_to = Some(crate::nav::Route::Home);
                        cx.notify();
                    })
                }));
                vec![group("Spotify connection", [row("Spotify").child(go).into_any_element()])]
            }
            Tab::Connection => {
                // The player on a phone signs in with the account, so there is no key.
                let key = (!crate::mobile()).then(|| self.connection_row(Step::Key, "Player key", "Change", cx));
                let rows = [self.player_row(cx), self.connection_row(Step::ClientId, "Client ID", "Change", cx)].into_iter().chain(key);
                let delete = super::dialog::button("set-forget", "Delete everything", true)
                    .flex_none()
                    .bg(theme::danger())
                    .text_color(theme::bright())
                    .on_click(cx.listener(|this, _, _, cx| this.ask_forget(cx)));
                let what = if crate::mobile() { "Logs you out, and removes your Client ID and settings from this phone." } else { "Logs you and the player out, and removes your Client ID, player key and settings from this PC." };
                let what = label(what, 13., FontWeight::NORMAL, theme::text_2());
                let start_over = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(20.))
                    .pt(px(4.))
                    .pb(px(12.))
                    .child(what.flex_1().min_w_0())
                    .child(delete)
                    .into_any_element();
                vec![group("Spotify connection", rows), group("Start over", [start_over])]
            }
        };
        let cards = div().relative().flex().flex_col().gap(px(14.)).children(cards);
        let across = self.main_w < BESIDE;
        super::pages::page()
            .when(!across, |d| d.flex_row())
            .gap(px(if across { 18. } else { 28. }))
            .child(
                div()
                    .when(!across, |d| d.w(px(TABS_W)))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(if across { 14. } else { 22. }))
                    .child(label("Settings", 32., FontWeight::BOLD, theme::text()).when(!super::room::phone(), |d| d.pl(px(16.))))
                    .child(self.tab_list(open, across, cx)),
            )
            .child(div().debug_selector(|| "settings".into()).when(!across, |d| d.flex_1()).min_w_0().max_w(px(WIDEST)).child(super::menu::slide(cards, ("settings-cards", open as usize), 0., 8.)))
            .into_any_element()
    }
}
