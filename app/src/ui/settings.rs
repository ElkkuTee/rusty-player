//! The settings page. What is on it comes from the list in `options.rs`.
use gpui::{AnimationExt, AnyElement, Context, Entity, Focusable, FontWeight, IntoElement, MouseButton, ParentElement, SharedString, SpringAnimation, SpringConfig, Styled, Window, div, prelude::*};

use super::options::{self, Kind, PARTS, Setting};
use super::shell::Shell;
use super::text_input::{InputEvent, TextInput};
use super::touch::Hot as _;
use super::zoom::px;
use super::{icon, label, theme};
use engine::backend::Msg;
use engine::look::Place;
use engine::store::Prefs;

pub(super) type Edit = fn(&mut Prefs);

const GLIDE: SpringConfig = SpringConfig::new(420., 36., 1.);
const LIST_W: f32 = 216.;
const LIST_GAP: f32 = 32.;
/// With less room than this the list lies on top of the settings.
const BESIDE: f32 = 640.;
const WIDEST: f32 = 720.;
const ROW_H: f32 = 60.;
const SEGMENT_H: f32 = 36.;

#[cfg(not(target_os = "macos"))]
pub(super) const START_LABEL: &str = "Open when Windows starts";
#[cfg(target_os = "macos")]
pub(super) const START_LABEL: &str = "Open when you log in";
#[cfg(not(target_os = "macos"))]
const STARTUP_FAILED: &str = "Could not change the Windows startup setting";
#[cfg(target_os = "macos")]
const STARTUP_FAILED: &str = "Could not change the login item";
#[cfg(not(target_os = "macos"))]
pub(super) const TRAY_LABEL: &str = "Keep running in the tray when closed";
#[cfg(target_os = "macos")]
pub(super) const TRAY_LABEL: &str = "Keep running in the menu bar when closed";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Look,
    Playing,
    Sound,
    Mini,
    Popups,
    Keys,
    Computer,
    Account,
}

impl Tab {
    pub(super) fn all() -> impl Iterator<Item = Tab> {
        use Tab::*;
        [Look, Playing, Sound, Mini, Popups, Keys, Computer, Account].into_iter().filter(|t| match t {
            Mini | Popups | Keys => !engine::mobile(),
            Sound => engine::mobile() || engine::effects::available(),
            _ => true,
        })
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Tab::Look => "Look",
            Tab::Playing => "Playing",
            Tab::Sound => "Sound",
            Tab::Mini => "Mini player",
            Tab::Popups => "Song popups",
            Tab::Keys => "Shortcuts",
            Tab::Computer if engine::mobile() => "This phone",
            Tab::Computer => "This computer",
            Tab::Account => "Account",
        }
    }

    /// What a phone says below the name.
    fn about(self) -> &'static str {
        match self {
            Tab::Look => "Layout, theme",
            Tab::Playing => "DJ X, what comes next",
            Tab::Sound => "Equalizer",
            Tab::Mini => "Place and shape",
            Tab::Popups => "Place and time",
            Tab::Keys => "Keys for everything",
            Tab::Computer if engine::feedback::is_open() => "Power, updates, feedback",
            Tab::Computer => "Power, screen, updates",
            Tab::Account => "Spotify, invite a friend",
        }
    }
}

pub(super) struct SettingsPage {
    pub find: Entity<TextInput>,
    /// The rare settings of the open group are in sight.
    pub more: bool,
    /// On a phone one group is open. If not, the page shows all of them.
    pub inside: bool,
    /// On a phone the search waits behind its button.
    pub looks: bool,
    /// The setting that someone looked for.
    lit: Option<&'static str>,
}

impl SettingsPage {
    pub fn new(cx: &mut Context<Shell>) -> Self {
        let find = cx.new(|cx| TextInput::new("Find a setting", cx));
        cx.subscribe(&find, |this, _, ev: &InputEvent, cx| {
            if let InputEvent::Changed(_) = ev {
                this.main_scroll.set_offset(Default::default());
                cx.notify();
            }
        })
        .detach();
        Self { find, more: false, inside: false, looks: false, lit: None }
    }
}

/// The box that rows of settings lie in.
pub(super) fn card() -> gpui::Div {
    theme::liquid(div(), theme::skin().card).flex().flex_col().px(px(card_x())).py(px(4.))
}

pub(super) fn named(name: impl Into<SharedString>, about: impl Into<SharedString>) -> gpui::Div {
    let about = about.into();
    div()
        .flex_1()
        .min_w_0()
        .py(px(10.))
        .child(label(name, 15., FontWeight::SEMIBOLD, theme::text()))
        .when(!about.is_empty(), |d| d.child(label(about, 13., FontWeight::NORMAL, theme::soft())))
}

pub(super) fn row(name: impl Into<SharedString>, about: impl Into<SharedString>) -> gpui::Div {
    div().min_h(px(ROW_H)).flex().items_center().gap(px(if super::room::phone() { 12. } else { 20. })).child(named(name, about))
}

/// The space beside the rows of a card.
pub(super) fn card_x() -> f32 {
    if super::room::phone() { 16. } else { 18. }
}

pub(super) fn heading(text: &'static str) -> gpui::Div {
    label(text, 18., FontWeight::BOLD, theme::text())
}

pub(super) fn part(name: &'static str, inside: impl IntoElement) -> AnyElement {
    div().flex().flex_col().gap(px(12.)).child(heading(name)).child(inside).into_any_element()
}

pub(super) fn chip(id: impl Into<gpui::ElementId>, name: SharedString, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(40.))
        .px(px(16.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(20.))
        .cursor_pointer()
        .bg(if on { theme::accent() } else { theme::key() })
        .when(!on, |d| d.hot(theme::track()))
        .child(label(name, 14., FontWeight::SEMIBOLD, if on { theme::on_accent() } else { theme::text() }))
}

/// How wide each choice is, so that the longest one fits.
fn segment_w(longest: usize) -> f32 {
    (longest as f32 * 7.6 + 22.).max(if super::room::phone() { 52. } else { 58. })
}

impl Shell {
    pub(super) fn edit_prefs(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Prefs)) {
        self.model.update(cx, |m, cx| {
            let before = m.prefs.clone();
            edit(&mut m.prefs);
            m.prefs.save();
            if m.prefs.start_with_windows != before.start_with_windows && !engine::system::set(m.prefs.start_with_windows) {
                m.prefs.start_with_windows = before.start_with_windows;
                m.prefs.save();
                m.handle(Msg::Notice(STARTUP_FAILED.into()), cx);
            }
            engine::files::player::fade(m.prefs.fade_seconds);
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
        (self.settings.more, self.settings.inside, self.settings.lit) = (false, true, None);
        self.settings.find.update(cx, |f, cx| f.set_text("", cx));
        self.model.update(cx, |m, cx| {
            m.settings_tab = tab;
            m.space = Default::default();
            cx.notify();
        });
    }

    /// The page from its beginning, which on a phone shows all the groups.
    pub(super) fn visit_settings(&mut self, cx: &mut Context<Self>) {
        let tab = self.model.read(cx).settings_tab;
        self.open_settings(tab, cx);
        (self.settings.inside, self.settings.looks) = (false, false);
        self.go(engine::nav::Route::Settings, cx);
        cx.notify();
    }

    /// Opens the page with this setting on it, and points at it.
    pub(super) fn find_setting(&mut self, name: &'static str, cx: &mut Context<Self>) {
        let place = match PARTS.iter().find(|(part, ..)| *part == name) {
            Some((.., tab)) => Some((*tab, false)),
            None => options::shown(self.model.read(cx)).find(|s| s.name == name).map(|s| (s.tab, s.rare)),
        };
        let Some((tab, rare)) = place else { return };
        self.open_settings(tab, cx);
        (self.settings.more, self.settings.lit) = (rare, Some(name));
        self.go(engine::nav::Route::Settings, cx);
    }

    pub(super) fn switch_control(&mut self, id: &'static str, on: bool, edit: Edit, cx: &mut Context<Self>) -> AnyElement {
        super::switch(id, on).debug_selector(move || id.into()).on_click(cx.listener(move |this, _, _, cx| this.edit_prefs(cx, edit))).into_any_element()
    }

    pub(super) fn pick_control<T: Copy + 'static>(&mut self, id: &'static str, choices: Vec<(SharedString, bool, T)>, edit: fn(&mut Prefs, T), cx: &mut Context<Self>) -> AnyElement {
        let at = choices.iter().position(|(_, on, _)| *on).unwrap_or(0);
        let wide = segment_w(choices.iter().map(|(name, ..)| name.chars().count()).max().unwrap_or(0));
        let glider = div()
            .absolute()
            .top(px(3.))
            .w(px(wide))
            .h(px(SEGMENT_H))
            .rounded(px(SEGMENT_H / 2.))
            .bg(theme::accent())
            .with_spring((id, choices.len()), SpringAnimation::new(GLIDE).to(px(3. + wide * at as f32)), |el, x| el.left(x));
        let segments = choices.into_iter().enumerate().map(|(i, (name, on, value))| {
            div()
                .id((id, i))
                .debug_selector(move || format!("{id}-{i}"))
                .relative()
                .w(px(wide))
                .h(px(SEGMENT_H))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(SEGMENT_H / 2.))
                .cursor_pointer()
                .child(label(name, 13., FontWeight::SEMIBOLD, if on { theme::on_accent() } else { theme::text() }).whitespace_nowrap())
                .on_click(cx.listener(move |this, _, _, cx| this.edit_prefs(cx, |p| edit(p, value))))
        });
        div()
            .debug_selector(move || id.into())
            .relative()
            .flex()
            .flex_none()
            .p(px(3.))
            .rounded(px(SEGMENT_H / 2. + 3.))
            .bg(theme::well())
            .child(glider)
            .children(segments)
            .into_any_element()
    }

    /// A small screen with a button for each place.
    pub(super) fn screen_picker(&mut self, id: &'static str, now: Option<Place>, pick: fn(&mut Self, Place, &mut Context<Self>), cx: &mut Context<Self>) -> AnyElement {
        const WIDE: f32 = 320.;
        const TALL: f32 = 184.;
        const SPOT: (f32, f32) = (56., 44.);
        let spots = Place::ALL.iter().enumerate().map(|(i, &place)| {
            let on = now == Some(place);
            let (across, down) = place.at();
            let (w, h) = if place.beside() { (12., 32.) } else { (34., 16.) };
            div()
                .id((id, i))
                .debug_selector(move || format!("{id}-{i}"))
                .group(place.name())
                .absolute()
                .left(px(8. + across * (WIDE - SPOT.0 - 18.)))
                .top(px(8. + down * (TALL - SPOT.1 - 18.)))
                .w(px(SPOT.0))
                .h(px(SPOT.1))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .tooltip(super::tip(place.name()))
                .child(div().w(px(w)).h(px(h)).rounded(px(5.)).bg(if on { theme::accent() } else { theme::track() }).when(!on, |d| d.group_hover(place.name(), |s| s.bg(theme::text_3()))))
                .on_click(cx.listener(move |this, _, _, cx| pick(this, place, cx)))
        });
        div().relative().flex_none().w(px(WIDE)).h(px(TALL)).rounded(px(14.)).bg(theme::well()).border_1().border_color(theme::line()).children(spots).into_any_element()
    }

    fn popup_place(&mut self, p: &Prefs, cx: &mut Context<Self>) -> AnyElement {
        let pick = |this: &mut Self, place, cx: &mut Context<Self>| {
            this.edit_prefs(cx, |p| p.popup.place = place);
            this.try_popup(cx);
        };
        let screen = self.screen_picker("popup-place", Some(p.popup.place), pick, cx);
        part("Where it shows", div().flex().items_center().gap(px(24.)).child(screen).child(heading(p.popup.place.name())))
    }

    pub(super) fn try_popup(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            m.tell(super::popup::Say::Test);
            cx.notify();
        });
    }

    pub(super) fn spotify_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let away = m.door() == super::setup::Door::App && m.open_step().is_some();
        let state = if away {
            super::setup::button("set-spotify", "Sign in", true)
                .self_center()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.model.update(cx, |m, cx| {
                        m.begin_spotify();
                        m.go_to = Some(engine::nav::Route::Home);
                        cx.notify();
                    })
                }))
                .into_any_element()
        } else {
            let state = if m.signed_in() { "Connected" } else if m.open_step().is_some() { "Not connected" } else { "Connecting" };
            label(state, 14., FontWeight::SEMIBOLD, theme::soft()).flex_none().into_any_element()
        };
        row("Spotify", "").child(state).into_any_element()
    }

    pub(super) fn forget_control(&mut self, cx: &mut Context<Self>) -> AnyElement {
        super::dialog::button("set-forget", "Delete everything", true)
            .debug_selector(|| "set-forget".into())
            .flex_none()
            .bg(theme::danger())
            .text_color(theme::bright())
            .on_click(cx.listener(|this, _, _, cx| this.ask_forget(cx)))
            .into_any_element()
    }

    pub(super) fn show_licences(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = write_licences(cx) {
            self.model.update(cx, |m, cx| m.show_notice(format!("Could not open the licences: {e}"), cx));
        }
    }

    fn setting_row(&mut self, setting: &'static Setting, p: &Prefs, first: bool, lit: bool, cx: &mut Context<Self>) -> AnyElement {
        let line = match setting.kind {
            Kind::Control(draw) => {
                let control = draw(self, p, cx);
                row(setting.name, setting.about).child(control).into_any_element()
            }
            Kind::Row(draw) => draw(self, p, cx),
        };
        div()
            .debug_selector(move || format!("setting {}", setting.name))
            .mx(px(-card_x()))
            .px(px(card_x()))
            .when(!first, |d| d.border_t_1().border_color(theme::line()))
            .when(lit, |d| d.bg(theme::selection()).rounded(px(10.)))
            .child(line)
            .into_any_element()
    }

    fn setting_card(&mut self, settings: Vec<&'static Setting>, p: &Prefs, cx: &mut Context<Self>) -> Option<AnyElement> {
        if settings.is_empty() {
            return None;
        }
        let lit = self.settings.lit;
        let rows: Vec<_> = settings.into_iter().enumerate().map(|(i, s)| self.setting_row(s, p, i == 0, lit == Some(s.name), cx)).collect();
        Some(card().children(rows).into_any_element())
    }

    /// The bigger parts above the rows of a group.
    fn parts(&mut self, tab: Tab, p: &Prefs, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match tab {
            Tab::Look => self.look_parts(p, cx),
            Tab::Sound => vec![self.equalizer_section(window, cx)],
            Tab::Keys => vec![self.keybinds_section(cx)],
            Tab::Mini => vec![self.mini_place(p, cx)],
            Tab::Popups if p.notify_track_change => vec![self.popup_place(p, cx)],
            _ => Vec::new(),
        }
    }

    fn found(&mut self, typed: &str, p: &Prefs, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let low = typed.to_lowercase();
        let parts: Vec<_> = PARTS
            .iter()
            .filter(|(name, also, tab)| options::part_shown(*tab) && { low.split_whitespace().all(|w| name.to_lowercase().contains(w) || also.contains(w)) })
            .enumerate()
            .map(|(i, &(name, _, tab))| {
                let open = super::setup::quiet_button(("found-part", i), "Open").self_center().on_click(cx.listener(move |this, _, _, cx| this.open_settings(tab, cx)));
                row(name, tab.name()).when(i > 0, |d| d.border_t_1().border_color(theme::line())).child(open).into_any_element()
            })
            .collect();
        let settings: Vec<_> = options::shown(self.model.read(cx)).filter(|s| s.fits(typed)).collect();
        if parts.is_empty() && settings.is_empty() {
            return vec![label("No setting with that name", 15., FontWeight::NORMAL, theme::soft()).debug_selector(|| "found-nothing".into()).into_any_element()];
        }
        let big = (!parts.is_empty()).then(|| card().children(parts).into_any_element());
        big.into_iter().chain(self.setting_card(settings, p, cx)).collect()
    }

    fn group_list(&self, open: Option<Tab>, across: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = Tab::all().enumerate().map(|(i, tab)| {
            let on = open == Some(tab);
            if across {
                return chip(("settings-tab", i), tab.name().into(), on).debug_selector(move || format!("settings-tab-{i}")).on_click(cx.listener(move |this, _, _, cx| this.open_settings(tab, cx)));
            }
            div()
                .id(("settings-tab", i))
                .debug_selector(move || format!("settings-tab-{i}"))
                .h(px(44.))
                .px(px(14.))
                .flex()
                .items_center()
                .rounded(px(theme::skin().row.max(10.)))
                .cursor_pointer()
                .map(|d| if on { d.bg(theme::key()) } else { d.hot(theme::haze()) })
                .child(label(tab.name(), 15., FontWeight::SEMIBOLD, if on { theme::text() } else { theme::soft() }))
                .on_click(cx.listener(move |this, _, _, cx| this.open_settings(tab, cx)))
        });
        div().debug_selector(|| "settings-tabs".into()).flex().map(|d| if across { d.flex_wrap().gap(px(8.)) } else { d.flex_col().gap(px(4.)) }).children(tabs)
    }

    fn find_field(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.settings.find.read(cx).focus_handle(cx);
        let typed = !self.settings.find.read(cx).text().is_empty();
        div()
            .debug_selector(|| "settings-find".into())
            .h(px(44.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(12.))
            .bg(theme::haze())
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&focus, cx))
            .child(icon("search", 18., theme::soft()))
            .child(div().flex_1().min_w_0().child(self.settings.find.clone()))
            .when(typed, |d| {
                let clear = div().id("settings-clear").p(px(8.)).mr(px(-8.)).cursor_pointer().tooltip(super::tip("Clear")).child(icon("close", 14., theme::soft()));
                d.child(clear.on_click(cx.listener(|this, _, _, cx| {
                    this.settings.find.update(cx, |f, cx| f.set_text("", cx));
                    cx.notify();
                })))
            })
    }

    /// The room for the settings themselves.
    pub(super) fn settings_w(&self) -> f32 {
        let room = self.main_w - 2. * super::room::page_x();
        if room < BESIDE { room } else { room - LIST_W - LIST_GAP }.min(WIDEST)
    }

    pub(super) fn settings_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (p, open) = {
            let m = self.model.read(cx);
            (m.prefs.clone(), m.settings_tab)
        };
        let typed = self.settings.find.read(cx).text().trim().to_owned();
        let looking = !typed.is_empty();
        let inside: Vec<AnyElement> = if looking {
            self.found(&typed, &p, cx)
        } else {
            let mut out = self.parts(open, &p, window, cx);
            let (rare, usual): (Vec<_>, Vec<_>) = options::shown(self.model.read(cx)).filter(|s| s.tab == open).partition(|s| s.rare);
            let (more, many) = (self.settings.more, rare.len());
            let shown = if more { usual.into_iter().chain(rare).collect() } else { usual };
            out.extend(self.setting_card(shown, &p, cx));
            if many > 0 {
                let flip = div()
                    .id("settings-more")
                    .debug_selector(|| "settings-more".into())
                    .h(px(44.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .self_start()
                    .rounded(px(10.))
                    .cursor_pointer()
                    .hot(theme::haze())
                    .child(label(if more { "Show less" } else { "Show more" }, 15., FontWeight::SEMIBOLD, theme::soft()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.more = !this.settings.more;
                        cx.notify();
                    }));
                out.push(flip.into_any_element());
            }
            out
        };
        if super::room::phone() {
            return self.phone_settings(looking, open, inside, &p, cx);
        }
        let across = self.main_w - 2. * super::room::page_x() < BESIDE;
        let cards = div().relative().w(px(self.settings_w())).flex().flex_col().gap(px(20.)).children(inside);
        let moved = ("settings-cards", if looking { usize::MAX } else { open as usize });
        super::pages::page()
            .when(!across, |d| d.flex_row())
            .gap(px(if across { 20. } else { LIST_GAP }))
            .child(
                div()
                    .when(!across, |d| d.w(px(LIST_W)))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(self.hello("Settings").pb(px(4.)))
                    .child(self.find_field(cx))
                    .child(self.group_list((!looking).then_some(open), across, cx)),
            )
            .child(div().debug_selector(|| "settings".into()).min_w_0().when(!across, |d| d.pt(px(theme::skin().title + 20.))).child(super::menu::slide(cards, moved, 0., 8.)))
            .into_any_element()
    }
}

impl Shell {
    /// The settings on a phone: big buttons for what people change most, then every group on a page of its own.
    fn phone_settings(&mut self, looking: bool, open: Tab, inside: Vec<AnyElement>, p: &Prefs, cx: &mut Context<Self>) -> AnyElement {
        let page = super::pages::page();
        let cards = |inside: Vec<AnyElement>| div().debug_selector(|| "settings".into()).flex().flex_col().gap(px(20.)).children(inside);
        if self.settings.inside && !looking {
            let head = div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(super::pages::back_button("settings-back").ml(px(-10.)).on_click(cx.listener(|this, _, _, cx| this.visit_settings(cx))))
                .child(self.hello(open.name()));
            return page.child(head).child(super::menu::slide(cards(inside), ("settings-cards", open as usize), 16., 0.)).into_any_element();
        }
        // Liquid glass has the settings in its menu. The others come here from Home.
        let back = (super::layouts::kind() != super::layouts::Kind::Glass).then(|| {
            super::pages::back_button("settings-leave").ml(px(-10.)).on_click(cx.listener(|this, _, _, cx| {
                if this.model.read(cx).history.can_back() { this.step(false, cx) } else { this.go(engine::nav::Route::Home, cx) }
            }))
        });
        let find = div()
            .id("settings-look")
            .debug_selector(|| "settings-look".into())
            .size(px(44.))
            .mr(px(-10.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hot(theme::haze())
            .child(icon("search", 20., theme::text()))
            .on_click(cx.listener(|this, _, window, cx| {
                this.settings.looks = !this.settings.looks;
                this.settings.find.update(cx, |f, cx| f.set_text("", cx));
                if this.settings.looks {
                    let focus = this.settings.find.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                }
                cx.notify();
            }));
        let head = div().flex().items_center().gap(px(4.)).children(back).child(self.hello("Settings").flex_1().min_w_0()).child(find);
        let page = page.child(head).children((looking || self.settings.looks).then(|| self.find_field(cx)));
        if looking {
            return page.child(cards(inside)).into_any_element();
        }
        let wide = ((self.main_w - 2. * super::room::page_x() - 12.) / 2.).floor();
        let sleeps = self.model.read(cx).sleep_left(cx.background_executor().now());
        let shuffle = self.model.read(cx).shuffle();
        let big = |id: &'static str, name: &'static str, now: SharedString, on: bool| {
            let (ink, soft) = if on { (theme::on_accent(), theme::on_accent()) } else { (theme::text(), theme::soft()) };
            div()
                .id(id)
                .debug_selector(move || id.into())
                .w(px(wide))
                .h(px(80.))
                .px(px(16.))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(6.))
                .rounded(px(16.))
                .cursor_pointer()
                .map(|d| if on { d.bg(theme::accent()) } else { theme::pane(d, 16.).hot(theme::haze()) })
                .child(label(name, 13., FontWeight::NORMAL, soft))
                .child(label(now, 17., FontWeight::BOLD, ink).truncate())
        };
        let theme_now = p.look.theme;
        let quick = [
            big("quick-shuffle", "Shuffle", shuffle.name().into(), shuffle.mixes()).on_click(cx.listener(|this, _, _, cx| this.open_sheet(super::player_bar::Open::Shuffle, cx))),
            big("quick-theme", "Theme", theme_now.name().into(), false).on_click(cx.listener(|this, _, _, cx| {
                this.edit_prefs(cx, |p| {
                    let all = engine::look::Theme::ALL;
                    let at = all.iter().position(|&t| t == p.look.theme).unwrap_or(0);
                    p.look.theme = all[(at + 1) % all.len()];
                })
            })),
            big("quick-power", "Save power", if p.save_battery { "On" } else { "Off" }.into(), p.save_battery).on_click(cx.listener(|this, _, _, cx| this.edit_prefs(cx, |p| p.save_battery = !p.save_battery))),
            big("quick-sleep", "Sleep timer", sleeps.clone().unwrap_or_else(|| "Off".into()).into(), sleeps.is_some()).on_click(cx.listener(|this, _, _, cx| this.open_sheet(super::player_bar::Open::Sleep, cx))),
        ];
        let groups = Tab::all().enumerate().map(|(i, tab)| {
            div()
                .id(("settings-tab", i))
                .debug_selector(move || format!("settings-tab-{i}"))
                .min_h(px(64.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .cursor_pointer()
                .when(i > 0, |d| d.border_t_1().border_color(theme::line()))
                .child(named(tab.name(), tab.about()))
                .child(icon("forward", 16., theme::soft()))
                .on_click(cx.listener(move |this, _, _, cx| this.open_settings(tab, cx)))
        });
        let groups = card().debug_selector(|| "settings-tabs".into()).children(groups.collect::<Vec<_>>());
        page.child(div().flex().flex_wrap().gap(px(12.)).children(quick)).child(groups).into_any_element()
    }
}

fn write_licences(cx: &gpui::App) -> std::io::Result<()> {
    let dir = engine::system::app_dir().ok_or(std::io::ErrorKind::NotFound)?;
    let file = dir.join("licences.txt");
    std::fs::create_dir_all(dir)?;
    std::fs::write(&file, include_str!("../../assets/licences.txt"))?;
    cx.open_with_system(&file);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_group_shows_too_much_at_once() {
        for tab in Tab::all() {
            let usual = options::ALL.iter().filter(|s| s.tab == tab && !s.rare).count();
            // Some are only for a phone or only for a computer.
            assert!(usual <= 12, "{} shows {usual} settings before “Show more”", tab.name());
        }
    }

    #[test]
    fn the_longest_choice_fits_its_button() {
        assert!(segment_w("Rediscover".len()) >= 90.);
        assert_eq!(segment_w(1), 58.);
    }
}
