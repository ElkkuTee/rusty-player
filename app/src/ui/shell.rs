use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, Context, Entity, FocusHandle, Focusable, FontWeight, IntoElement, KeyBinding, ParentElement,
    Render, SharedString, Styled, Window, WindowControlArea, actions,
    div, prelude::*,
};

use super::player_bar::PlayerBar;
use super::side::Side;
use super::text_input::{InputEvent, TextInput};
use super::tracks::Sort;
use super::{Model, art, icon, label, theme};
use crate::backend::{Backend, Request};
use crate::keybinds::Act;
use crate::nav::Route;
use crate::player::{Command, Health};
use super::menu::Menu;
use super::setup::Door;
use super::zoom::px;

pub(super) const GAP: f32 = 8.0;
/// What stays visible below the field someone types in, which is mostly its button.
const BELOW_FIELD: f32 = 72.;
pub(super) const EDGE: f32 = 12.;
pub(super) const RAIL_W: f32 = 68.;
const STRIP: f32 = 56.;
const PLAYER_BOTTOM: f32 = 16.;
const MAIN_LEAST: f32 = 500.;
pub(super) const LIB_W: f32 = 320.0;
pub(super) const SIDE_W: f32 = 336.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum LibFilter {
    #[default]
    Playlists,
    Albums,
    Artists,
    Podcasts,
    Audiobooks,
}

impl LibFilter {
    pub(super) const ALL: [LibFilter; 5] =
        [LibFilter::Playlists, LibFilter::Albums, LibFilter::Artists, LibFilter::Podcasts, LibFilter::Audiobooks];

    pub(super) fn name(self) -> &'static str {
        match self {
            LibFilter::Playlists => "Playlists",
            LibFilter::Albums => "Albums",
            LibFilter::Artists => "Artists",
            LibFilter::Podcasts => "Podcasts",
            LibFilter::Audiobooks => "Audiobooks",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum LibSort {
    #[default]
    Recents,
    Alphabetical,
    Creator,
}

impl LibSort {
    pub(super) fn next(self) -> Self {
        match self {
            LibSort::Recents => LibSort::Alphabetical,
            LibSort::Alphabetical => LibSort::Creator,
            LibSort::Creator => LibSort::Recents,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            LibSort::Recents => "Recents",
            LibSort::Alphabetical => "Alphabetical",
            LibSort::Creator => "Creator",
        }
    }
}


actions!(
    shell,
    [PlayPause, Next, Prev, VolumeUp, VolumeDown, Mute, ToggleShuffle, ToggleRepeat, LikeSong, FocusSearch, FindInPage, Back, Forward, GoHome, GoLiked, GoSettings, TogglePanel, ToggleQueue, GoEqualizer, ToggleOverlay, ToggleLibrary, ShowKeys, Dismiss]
);

const CONTEXT: &str = "Shell";
const MAC: bool = cfg!(target_os = "macos");
const SPECTRUM_FRAME: Duration = Duration::from_millis(33);
/// How often a phone looks whether the equalizer is open.
const SPECTRUM_REST: Duration = Duration::from_millis(500);

pub fn bind_keys(cx: &mut gpui::App) {
    let free = Some("Shell && !TextInput && !Menu");
    let moves = Some("Shell && !TextInput && !Menu");
    let any = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("space", PlayPause, free),
        KeyBinding::new("m", Mute, free),
        KeyBinding::new(primary!("right"), Next, moves),
        KeyBinding::new(primary!("left"), Prev, moves),
        KeyBinding::new(primary!("up"), VolumeUp, moves),
        KeyBinding::new(primary!("down"), VolumeDown, moves),
        KeyBinding::new(primary!("s"), ToggleShuffle, any),
        KeyBinding::new(primary!("r"), ToggleRepeat, any),
        KeyBinding::new("alt-shift-b", LikeSong, any),
        KeyBinding::new(primary!("k"), FocusSearch, any),
        KeyBinding::new(primary!("l"), FocusSearch, any),
        KeyBinding::new(primary!("f"), FindInPage, any),
        KeyBinding::new("alt-left", Back, any),
        KeyBinding::new("alt-right", Forward, any),
        KeyBinding::new("alt-shift-h", GoHome, any),
        KeyBinding::new("alt-shift-s", GoLiked, any),
        KeyBinding::new("alt-shift-r", TogglePanel, any),
        KeyBinding::new("alt-shift-q", ToggleQueue, any),
        KeyBinding::new("alt-shift-l", ToggleLibrary, any),
        KeyBinding::new("alt-shift-t", GoEqualizer, any),
        KeyBinding::new("alt-shift-o", ToggleOverlay, any),
        KeyBinding::new(primary!(","), GoSettings, any),
        KeyBinding::new("f1", ShowKeys, any),
        KeyBinding::new("escape", Dismiss, any),
        KeyBinding::new("escape", Dismiss, Some("Dialog > TextInput")),
    ]);
}


pub struct Shell {
    pub(super) model: Entity<Model>,
    pub(super) bar: Entity<PlayerBar>,
    pub(super) side: Entity<Side>,
    pub(super) search: Entity<TextInput>,
    pub(super) filter: Entity<TextInput>,
    pub(super) lib_filter: LibFilter,
    pub(super) lyrics: super::lyrics::Reader,
    pub(super) picks: super::picks::Picks,
    pub(super) look_page: super::look::LookPage,
    pub(super) slides: super::look::Slides,
    pub(super) main_w: f32,
    pub(super) dates: bool,
    page_shown: Option<Route>,
    page_seq: usize,
    pub(super) sort: Sort,
    pub(super) list_scroll: gpui::ListState,
    pub(super) folded: bool,
    pub(super) main_scroll: gpui::ScrollHandle,
    pub(super) wheel: super::scroll::Wheel,
    pub(super) climb: super::scroll::Climb,
    pub(super) dialog_scroll: gpui::ScrollHandle,
    /// How high the keyboard was, and the field that was moved above it.
    keys: f32,
    kept: Option<(FocusHandle, f32)>,
    pub(super) bar_held: Rc<std::cell::Cell<Option<gpui::Pixels>>>,
    pub(super) list_view: Rc<Vec<usize>>,
    pub(super) list_gone: super::leave::Leavings<(usize, crate::web_api::library::Track)>,
    pub(super) heroes: super::hero::Heroes,
    pub(super) description: Rc<std::cell::RefCell<super::pages::Description>>,
    pub(super) grid_at: Rc<std::cell::RefCell<std::collections::HashMap<SharedString, (f32, f32)>>>,
    pub(super) view: Rc<Vec<usize>>,
    pub(super) menu: Option<Menu>,
    pub(super) menu_seq: u64,
    pub(super) dialog: Option<super::dialog::Dialog>,
    pub(super) confirm_row: Option<String>,
    pub(super) lib_gone: super::leave::Leavings<(crate::web_api::library::Card, Option<std::sync::Arc<gpui::Image>>)>,
    pub(super) dialog_seq: u64,
    pub(super) edit_name: Entity<TextInput>,
    pub(super) edit_desc: Entity<TextInput>,
    pub(super) lib_search: Entity<TextInput>,
    pub(super) add_search: Entity<TextInput>,
    lib_for_add: bool,
    side_was_open: bool,
    pub(super) lib_sort: LibSort,
    pub(super) lib_rows: Rc<std::cell::RefCell<Vec<(gpui::Pixels, gpui::Pixels)>>>,
    pub(super) focus: FocusHandle,
    pub(super) search_seq: u64,
    pub(super) profile: super::Popover,
    pub(super) lib_open: bool,
    lib_shown: super::library::Linger,
    pub(super) inputs: super::setup::Inputs,
    pub(super) equalizer: super::equalizer::Equalizer,
    pub(super) binds: super::keybinds::Binds,
    pub(super) files_shown: super::files::Shown,
    pub(super) phone_told: Option<super::device::Told>,
}

impl Shell {
    pub fn attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.clone();
        window.on_window_should_close(cx, move |window, cx| !(model.read(cx).prefs.close_to_tray && crate::tray::hide(window, cx)));
        cx.observe_window_activation(window, |this, window, cx| {
            let active = window.is_window_active();
            // Android tells the person every time an app looks at what they copied.
            let copied = (active && !crate::MOBILE).then(|| cx.read_from_clipboard().and_then(|c| c.text())).flatten();
            if active {
                // The window may be a new one that knows nothing yet.
                this.forget_told(cx);
            } else {
                this.stop_recording(cx);
            }
            this.model.update(cx, |m, cx| {
                m.window_active = active;
                if active {
                    m.look_for_music();
                    m.refresh_setup();
                    cx.notify();
                }
                m.request(Request::Focus(active));
                if let Some(text) = copied {
                    m.check_clipboard(&text);
                }
            });
        })
        .detach();
    }

    pub fn new(backend: Backend, cx: &mut Context<Self>) -> Self {
        let model = cx.new(|_| Model::new(backend.requests.clone()));
        let messages = backend.messages.clone();
        let m = model.downgrade();
        cx.spawn(async move |_, cx| {
            while let Ok(msg) = messages.recv().await {
                if m.update(cx, |model, cx| model.handle(msg, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        model.update(cx, |m, _| {
            m.refresh_setup();
            m.fx_changed();
        });
        if model.read(cx).prefs.start_with_windows {
            std::thread::spawn(|| crate::system::set(true));
        }
        if crate::mobile() {
            Self::take_back(cx);
            #[cfg(target_os = "android")]
            cx.spawn(async move |this, cx| {
                let changes = crate::android::cover_changes();
                while changes.recv().await.is_ok() && this.update(cx, |_: &mut Self, cx| cx.notify()).is_ok() {}
            })
            .detach();
            // The window starts active, so nothing else asks for this the first time.
            model.update(cx, |m, _| {
                m.look_for_music();
            });
        }
        let feeder = model.downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let tick = |m: &mut Model, cx: &mut Context<Model>| {
                    m.feed_queue();
                    m.watch_controls(cx);
                    m.watch_for_stuck_song(cx);
                    if matches!(m.door(), Door::Setup(_)) {
                        m.refresh_setup();
                        cx.notify();
                    }
                };
                if feeder.update(cx, tick).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let mut wait = SPECTRUM_FRAME;
            loop {
                cx.background_executor().timer(wait).await;
                let drawn = this.update(cx, |this: &mut Self, cx| {
                    this.model.update(cx, |m, cx| {
                        m.arm_effects();
                        m.watch_for_silence(cx);
                    });
                    let moves = this.spectrum_moves(cx);
                    crate::effects::watch(moves);
                    if moves {
                        cx.notify();
                    }
                    moves
                });
                let Ok(moves) = drawn else { break };
                wait = if crate::MOBILE && !moves { SPECTRUM_REST } else { SPECTRUM_FRAME };
            }
        })
        .detach();
        let requests = backend.requests.clone();
        let stopped = backend.stopped.clone();
        cx.on_app_quit(move |_, _| {
            crate::effects::stop();
            let _ = requests.try_send(Request::Shutdown);
            let stopped = stopped.clone();
            async move {
                let _ = stopped.recv().await;
            }
        })
        .detach();
        cx.observe(&model, |this, model, cx| {
            if let Some(r) = model.update(cx, |m, _| m.go_to.take()) {
                this.go(r, cx);
            }
            this.match_look(cx);
            cx.notify();
        })
        .detach();
        super::overlay::follow(&model, cx);
        super::popup::follow(&model, cx);
        let prefs = model.read(cx).prefs.clone();
        let binds = super::keybinds::Binds::new(&prefs, cx);
        let bar = cx.new(|cx| PlayerBar::new(model.clone(), cx));
        let side = cx.new(|cx| Side::new(model.clone(), cx));
        let search = cx.new(|cx| TextInput::new("Songs, artists, albums", cx).letter(18.));
        let filter = cx.new(|cx| TextInput::new("Find in this list", cx));
        let lib_search = cx.new(|cx| TextInput::new("Search in Your Library", cx));
        let add_search = cx.new(|cx| TextInput::new("Find a playlist", cx));
        cx.subscribe(&add_search, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&lib_search, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        let edit_name = cx.new(|cx| TextInput::new("Add a name", cx));
        let edit_desc = cx.new(|cx| TextInput::new("Add an optional description", cx));
        for input in [&edit_name, &edit_desc] {
            cx.subscribe(input, |this, _, ev: &InputEvent, cx| match ev {
                InputEvent::Submit(_) => this.save_dialog(cx),
                InputEvent::Changed(_) => cx.notify(),
            })
            .detach();
        }
        cx.subscribe(&search, |this, _, ev: &InputEvent, cx| match ev {
            InputEvent::Changed(q) => this.on_search(q.clone(), false, cx),
            InputEvent::Submit(q) => this.on_search(q.clone(), true, cx),
        })
        .detach();
        cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        let mut shell = Self {
            model,
            bar,
            side,
            search,
            filter,
            lib_filter: LibFilter::default(),
            lyrics: Default::default(),
            picks: Default::default(),
            look_page: Default::default(),
            slides: Default::default(),
            main_w: 0.,
            dates: false,
            page_shown: None,
            page_seq: 0,
            sort: Sort::default(),
            list_scroll: gpui::ListState::new(0, gpui::ListAlignment::Top, px(600.)),
            folded: false,
            main_scroll: gpui::ScrollHandle::new(),
            wheel: Default::default(),
            climb: Default::default(),
            dialog_scroll: gpui::ScrollHandle::new(),
            keys: 0.,
            kept: None,
            bar_held: Rc::default(),
            list_view: Rc::default(),
            list_gone: Default::default(),
            grid_at: Rc::default(),
            heroes: super::hero::Heroes::default(),
            description: Rc::default(),
            view: Rc::default(),
            menu: None,
            menu_seq: 0,
            dialog: None,
            confirm_row: None,
            lib_gone: Default::default(),
            dialog_seq: 0,
            edit_name,
            edit_desc,
            lib_search,
            add_search,
            lib_for_add: false,
            side_was_open: false,
            lib_sort: LibSort::default(),
            lib_rows: Rc::default(),
            focus: cx.focus_handle(),
            search_seq: 0,
            profile: super::Popover::default(),
            lib_open: false,
            lib_shown: Default::default(),
            inputs: super::setup::Inputs::new(cx),
            equalizer: Default::default(),
            binds,
            files_shown: Default::default(),
            phone_told: None,
        };
        shell.match_look(cx);
        shell.settle_look();
        shell
    }

    pub(super) fn player(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut super::Model) -> Vec<Command>) {
        self.model.update(cx, |m, cx| {
            let cmds = f(m);
            m.send(cmds);
            cx.notify();
        });
    }

    fn shortcuts(&self, root: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let context = if self.binds.recording.is_some() { "Recording" } else if self.menu.is_some() { "Shell Menu" } else { CONTEXT };
        root.key_context(context)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_action(cx.listener(|this, _: &ToggleOverlay, _, cx| this.act(Act::Overlay, cx)))
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.dismiss(window, cx)))
            .on_action(cx.listener(|this, _: &ShowKeys, window, cx| this.toggle_keys(window, cx)))
            .on_action(cx.listener(|this, _: &GoSettings, _, cx| this.go(Route::Settings, cx)))
            .on_action(cx.listener(|this, _: &GoEqualizer, _, cx| {
                this.open_settings(super::settings::Tab::Sound, cx);
                this.go(Route::Settings, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleQueue, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.show_side(super::SideTab::Queue);
                    cx.notify();
                })
            }))
            .on_action(cx.listener(|this, _: &ToggleLibrary, _, cx| this.toggle_library(cx)))
            .on_action(cx.listener(|this, _: &PlayPause, _, cx| this.act(Act::PlayPause, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.act(Act::Next, cx)))
            .on_action(cx.listener(|this, _: &Prev, _, cx| this.act(Act::Prev, cx)))
            .on_action(cx.listener(|this, _: &VolumeUp, _, cx| this.act(Act::Louder, cx)))
            .on_action(cx.listener(|this, _: &VolumeDown, _, cx| this.act(Act::Quieter, cx)))
            .on_action(cx.listener(|this, _: &Mute, _, cx| this.act(Act::Mute, cx)))
            .on_action(cx.listener(|this, _: &ToggleShuffle, _, cx| this.player(cx, |m| vec![m.playback.toggle_shuffle()])))
            .on_action(cx.listener(|this, _: &ToggleRepeat, _, cx| this.player(cx, |m| m.playback.cycle_repeat().into_iter().collect())))
            .on_action(cx.listener(|this, _: &LikeSong, _, cx| this.act(Act::Like, cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| this.open_search(window, cx)))
            .on_action(cx.listener(|this, _: &FindInPage, window, cx| {
                let f = this.filter.read(cx).focus_handle(cx);
                window.focus(&f, cx);
                this.menu = None;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Back, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &Forward, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &GoHome, _, cx| this.go(Route::Home, cx)))
            .on_action(cx.listener(|this, _: &GoLiked, _, cx| this.go(Route::Liked, cx)))
            .on_action(cx.listener(|this, _: &TogglePanel, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.side_open = !m.side_open;
                    cx.notify();
                })
            }))
    }

    pub(super) fn nudge_volume(&mut self, by: i16, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            m.set_volume((i16::from(m.playback.volume) + by).clamp(0, 100) as u8, true);
            cx.notify();
        })
    }

    /// Keeps the field someone types in above the keyboard, and leaves it when the keyboard goes away.
    fn follow_keys(&mut self, keys: f32, window: &mut Window, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.keys, keys);
        let Some((field, place)) = super::text_input::typing(window) else {
            self.kept = None;
            return;
        };
        if before > 0. && keys == 0. {
            return window.focus(&self.focus, cx);
        }
        let now = Some((field, keys));
        if keys == 0. || self.kept == now {
            return;
        }
        self.kept = now;
        let hidden = place.bottom() + px(BELOW_FIELD + keys) - window.viewport_size().height;
        if hidden > gpui::px(0.) {
            let scroll = if self.dialog.is_some() { &self.dialog_scroll } else { &self.main_scroll };
            scroll.set_offset(scroll.offset() - gpui::point(gpui::px(0.), hidden));
        }
    }

    /// Someone who scrolls through what they searched for is done typing.
    fn read_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lists = [&self.search, &self.filter, &self.lib_search, &self.add_search];
        if self.keys > 0. && lists.iter().any(|input| input.read(cx).focus_handle(cx).is_focused(window)) {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    fn reset_page_state(&mut self, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        self.sort = Sort::default();
        self.picks = Default::default();
        self.menu = None;
        self.filter.update(cx, |f, cx| f.set_text("", cx));
        self.list_scroll.reset(0);
        self.main_scroll.set_offset(gpui::Point::default());
        self.wheel.stop();
        self.climb.stop();
        self.list_view = Rc::default();
        self.list_gone.clear();
    }

    pub(super) fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        if !matches!(route, Route::Search(_)) {
            self.search.update(cx, |s, cx| s.set_text("", cx));
        }
        if super::room::phone() {
            self.lib_open = false;
        }
        self.reset_page_state(cx);
        self.model.update(cx, |m, cx| {
            if let Route::Search(q) = m.history.current().clone() {
                m.remember_search(&q);
            }
            m.navigate(route);
            cx.notify();
        });
    }

    pub(super) fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let moved = self.model.update(cx, |m, _| if forward { m.history.forward() } else { m.history.back() });
        if !moved {
            return;
        }
        self.reset_page_state(cx);
        let q = self.model.update(cx, |m, cx| {
            m.load_current();
            cx.notify();
            match m.history.current() {
                Route::Search(q) => q.clone(),
                _ => String::new(),
            }
        });
        self.search.update(cx, |s, cx| s.set_text(&q, cx));
        if !q.is_empty() {
            self.model.read(cx).request(Request::Search(q));
        }
    }

    pub(super) fn play(&self, context: Option<String>, uris: Vec<String>, track: String, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            m.play_in(context, uris, track);
            m.tell_if_waiting(cx);
        });
    }

    fn notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = self.model.read(cx);
        let p = &m.playback;
        if crate::mobile() {
            return None;
        }
        let (title, body, action): (&str, String, Option<(SharedString, Request)>) = match &p.health {
            Health::Running | Health::Starting | Health::NotInstalled | Health::NoKey => return None,
            Health::Expired => (
                "Soloist has expired",
                m.setup.install_error().unwrap_or("Spotify's player stops working after about 90 days.").to_owned(),
                Some((m.setup.update_button(), Request::InstallPlayer)),
            ),
            Health::Stopped(why) => ("Player stopped", why.clone(), Some(("Restart player".into(), Request::RestartPlayer))),
        };
        Some(self.card(title, body, action))
    }

    fn card(&self, title: &str, body: String, action: Option<(SharedString, Request)>) -> AnyElement {
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(22.))
            .rounded(px(18.))
            .bg(theme::card())
            .child(label(SharedString::from(title.to_owned()), 24., FontWeight::BOLD, theme::text()))
            .child(label(body, 14., FontWeight::NORMAL, theme::text_2()));
        if let Some((text, req)) = action {
            let model = self.model.clone();
            card = card.child(super::setup::button(SharedString::from(format!("card-{title}")), text, true).on_click(move |_, _, cx| {
                model.update(cx, |m, cx| {
                    m.card_action(req.clone());
                    cx.notify();
                })
            }));
        }
        card.into_any_element()
    }

    fn nav_button(&self, id: &'static str, name: &'static str, enabled: bool, forward: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let b = div()
            .id(id)
            .size(px(32.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .relative()
            .bg(theme::well())
            .occlude()
            .when(enabled, |d| d.child(super::motion::halo(id, theme::track(), 16.)))
            .child(icon(name, 18., if enabled { theme::text() } else { theme::text_3() }));
        if enabled {
            b.cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.step(forward, cx)))
        } else {
            b
        }
    }

    pub(super) fn profile_button(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let me = self.model.update(cx, |m, _| m.me.clone().map(|me| (m.cover(me.image.as_deref()), me.name)));
        me.map(|(image, name)| {
            let initial: String = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            let open = self.profile.open;
            let pill = |id: &'static str| {
                div()
                    .id(id)
                    .w(px(40.))
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .child(
                        div().size(px(40.)).flex_none().rounded_full().bg(theme::raised()).flex().items_center().justify_center().child(
                            match image.clone() {
                                Some(i) => art(Some(i), px(40.), px(20.)),
                                None => label(initial.clone(), 14., FontWeight::BOLD, theme::text()).into_any_element(),
                            },
                        ),
                    )
            };
            let menu = self.profile_menu(super::menu::PROFILE_W, cx).map(|list| {
                let out = cx.listener(|this, _, _, cx| {
                    this.profile.dismiss();
                    cx.notify();
                });
                let list = super::library::dropping("profile-drop", open, super::menu::profile_h(), list, out);
                div().absolute().top(px(40. - super::menu::profile_h())).left(px(54.)).child(list)
            });
            div()
                .relative()
                .child(pill("profile").rounded_full().occlude().hover(|s| s.bg(theme::raised())).on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.profile.press();
                        cx.notify();
                    }),
                ))
                .children(menu)
        })
    }

    fn nav_arrows(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let (can_back, can_forward) = {
            let h = &self.model.read(cx).history;
            (h.can_back(), h.can_forward())
        };
        (can_back || can_forward).then(|| {
            div()
                .flex()
                .flex_none()
                .gap(px(6.))
                .child(self.nav_button("back", "back", can_back, false, cx))
                .child(self.nav_button("forward", "forward", can_forward, true, cx))
        })
    }

    fn top_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let control = |id: &'static str, name: &str, area: WindowControlArea, over: gpui::Rgba| {
            div()
                .id(id)
                .relative()
                .child(super::motion::halo(id, over, 12.))
                .w(px(40.))
                .h(px(32.))
                .rounded(px(12.))
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .window_control_area(area)
                .child(icon(name, 16., theme::soft()))
        };
        let arrows = self.nav_arrows(cx);
        let overlay = super::library::icon_button("top-overlay", "overlay")
            .debug_selector(|| "top-overlay".into())
            .occlude()
            .tooltip(super::tip("Overlay above other windows"))
            .when(self.model.read(cx).prefs.overlay, |d| d.bg(theme::key()))
            .on_click(|_, _, cx| cx.defer(super::overlay::toggle));
        let update = self.update_button(cx);
        div()
            .absolute()
            .top(px(super::room::top() - STRIP))
            .left_0()
            .right_0()
            .h(px(STRIP - 4.))
            .pl(px(24.))
            .pr(px(EDGE))
            .flex()
            .items_center()
            .gap(px(4.))
            .window_control_area(WindowControlArea::Drag)
            .when(MAC, |d| {
                d.on_mouse_down(gpui::MouseButton::Left, |ev, window, _| {
                    if ev.click_count == 2 {
                        window.titlebar_double_click();
                    } else {
                        window.start_window_move();
                    }
                })
            })
            .children(arrows)
            .child(div().flex_1())
            .children(update)
            .when(!crate::mobile(), |d| d.child(overlay))
            .when(!MAC && !crate::mobile(), |d| {
                let (max, size) = if window.is_maximized() { ("win-restore", "win-max") } else { ("win-max", "win-max") };
                d.child(control("win-min", "win-min", WindowControlArea::Min, theme::track()))
                    .child(control(size, max, WindowControlArea::Max, theme::track()))
                    .child(control("win-close", "win-close", WindowControlArea::Close, theme::danger()))
            })
    }

    pub(super) fn toggle_library(&mut self, cx: &mut Context<Self>) {
        self.lib_open = !self.lib_open;
        self.model.update(cx, |m, _| m.add_open = false);
        cx.notify();
    }

}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.model.update(cx, |m, _| m.covers.new_frame());
        let route_now = self.model.read(cx).history.current().clone();
        let same = matches!((&self.page_shown, &route_now), (Some(Route::Search(_)), Route::Search(_))) || self.page_shown.as_ref() == Some(&route_now);
        self.page_seq += usize::from(!same);
        self.page_shown = Some(route_now.clone());
        let add = self.model.read(cx).add_open;
        if add && !self.lib_open {
            self.lib_open = true;
            self.lib_for_add = true;
        }
        if !add && std::mem::take(&mut self.lib_for_add) {
            self.lib_open = false;
        }
        let drawer = |open: bool, w: f32| if open { w + EDGE } else { 0. };
        let door = self.model.read(cx).door();
        let outside = matches!(door, Door::Welcome | Door::NeedsPremium);
        let song = self.model.read(cx).front().is_some() && door == Door::App;
        let space = super::room::measure(window, song, crate::mobile());
        let phone = space.phone;
        if crate::mobile() {
            self.tell_phone(phone, cx);
            self.follow_keys(space.keys, window, cx);
        }
        let (above, right, below, left) = space.covered;
        let room = super::zoom::unpx(window.viewport_size().width) - EDGE - RAIL_W - GAP - left - right;
        let side_open = self.model.read(cx).side_open;
        if !phone && self.lib_open && side_open && room - drawer(true, LIB_W) - drawer(true, SIDE_W) < MAIN_LEAST {
            if self.side_was_open {
                self.model.update(cx, |m, _| m.close_side());
            } else {
                self.lib_open = false;
            }
        }
        let side_open = self.model.read(cx).side_open;
        self.side_was_open = side_open;
        let stage_w = room - drawer(self.lib_open, LIB_W);
        self.main_w = if phone { space.wide - left - right } else { stage_w - drawer(side_open, SIDE_W) };
        self.dates = self.main_w > super::pages::DATES_ROOM
            && self.model.read(cx).pages.get(&route_now).is_some_and(|p| p.tracks.iter().any(|t| !t.added.is_empty()));
        self.heroes.frame(&route_now, window);
        self.profile.frame();
        let notice = self.notice(cx);
        let toast = self.model.read(cx).notice.clone();
        let (content, scrolls) = match door {
            Door::Welcome => (self.welcome_page(cx), false),
            Door::NeedsPremium => (self.needs_premium_page(cx), false),
            Door::Setup(step) if route_now != Route::Settings => (self.setup_page(step, cx), true),
            _ if phone && self.lib_open => (self.library_panel(window, cx), false),
            _ if self.lyrics.full => (div().into_any_element(), false),
            _ => self.main_content(window, cx),
        };
        let main = div()
            .id("main")
            .debug_selector(|| "main".into())
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .occlude()
            .children(notice.map(|n| div().flex_none().px(px(24.)).pt(px(space.top)).child(n)));
        let main = if scrolls {
            let page = div().id("main-scroll").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.main_scroll).child(super::motion::page_in(div().w_full().child(content), self.page_seq));
            let bar = super::scroll::bar(self.main_scroll.clone(), self.bar_held.clone()).right(px(6.)).top(px(space.top)).bottom(px(space.floor));
            // What scrolls by fades out behind the clock and the battery.
            let under_clock = (above > 0. && self.main_scroll.offset().y < gpui::px(-1.)).then(|| {
                let ink = theme::base();
                let fade = gpui::linear_gradient(180., gpui::linear_color_stop(ink, 0.55), gpui::linear_color_stop(ink.opacity(0.), 1.));
                div().absolute().top_0().left_0().right_0().h(px(above + 14.)).bg(fade)
            });
            main.child(div().relative().flex_1().min_h_0().flex().flex_col().child(page).children(under_clock).child(bar))
        } else {
            main.child(super::motion::page_in(div().flex_1().min_h_0().flex().flex_col().child(content), self.page_seq))
        };
        let row = |bottom: f32| div().absolute().bottom(px(bottom)).left_0().right_0().flex().justify_center();
        let picks = self.picks_bar(cx);
        let picking = picks.is_some();
        let main = main.children(picks.map(|bar| row(space.floor).child(bar)));
        if outside {
            self.lib_open = false;
        }
        let shelf = (!phone && self.lib_shown.shows(self.lib_open)).then(|| self.library_panel(window, cx));
        let rail = self.rail(cx).into_any_element();
        let add_card = self.add_card(window, cx).into_any_element();
        let strip = self.top_strip(window, cx).into_any_element();
        let reading = self.lyrics.full;
        let full = reading.then(|| div().relative().size_full().occlude().child(self.lyrics_page(true, window, cx)));
        let menu = self.menu_layer(window, cx);
        let dialog = self.dialog_layer(window, cx);
        if window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        let me = cx.entity().downgrade();
        let blur = gpui::canvas(|_, _, _| (), move |_, _, window, _| {
            let reader = me.clone();
            window.on_mouse_event(move |ev: &gpui::ScrollEvent, phase, window, cx| {
                let moves = matches!(ev.delta, gpui::ScrollDelta::Pixels(by) if by != gpui::Point::default());
                if phase == gpui::DispatchPhase::Capture && ev.source == gpui::ScrollSource::Touch && moves {
                    reader.update(cx, |this, cx| this.read_on(window, cx)).ok();
                }
            });
            let me = me.clone();
            window.on_mouse_event(move |ev: &gpui::MouseDownEvent, phase, window, cx| {
                if phase != gpui::DispatchPhase::Capture {
                    return;
                }
                me.update(cx, |this, cx| {
                    this.stop_recording(cx);
                    let elsewhere = !this.focus.is_focused(window);
                    window.focus(&this.focus, cx);
                    if elsewhere {
                        cx.notify();
                    }
                    if let gpui::MouseButton::Navigate(direction) = ev.button {
                        this.step(direction == gpui::NavigationDirection::Forward, cx);
                    }
                })
                .ok();
            });
        })
        .absolute()
        .size_0();
        let toast = toast.map(|t| {
            let pill = theme::floating(div(), 22.).max_w(px(if phone { space.wide - 24. } else { 560. })).px(px(20.)).py(px(11.)).child(label(t.clone(), 14., FontWeight::MEDIUM, theme::text()));
            row(if picking { space.floor + 60. } else { space.floor }).child(super::menu::reveal(pill, SharedString::from(format!("toast|{t}")), 8.))
        });
        let player_w = (stage_w * 0.855).max((stage_w - 2. * EDGE).min(880.)).min(1240.);
        let player = (door == Door::App).then(|| row(PLAYER_BOTTOM + space.low).child(div().debug_selector(|| "player".into()).w(px(player_w)).occlude().children(super::touch::steady()).child(self.bar.clone())));
        let root = div().id("root").child(super::touch::fingers()).child(self.climb.catch()).child(blur).child(self.wheel.catch());
        if phone {
            let bare = door != Door::App && !(matches!(door, Door::Setup(_)) && route_now == Route::Settings);
            let frame = self.phone_frame(main.into_any_element(), bare, toast.map(IntoElement::into_any_element), cx);
            return self
                .shortcuts(root, cx)
                .size_full()
                .text_color(theme::text())
                .font_family(theme::font())
                .child(frame)
                .children(menu)
                .children(dialog)
                .children(self.heroes.overlay())
                .child(super::touch::menus());
        }
        self.shortcuts(root, cx)
            .size_full()
            .text_color(theme::text())
            .font_family(theme::font())
            .window_control_area(WindowControlArea::Drag)
            .children(full)
            .when(!reading, |d| {
                let side = div().h_full().flex_none().pt(px(space.top)).pb(px(space.floor)).occlude().child(self.side.clone());
                let shelf = super::library::drawer("lib-w", self.lib_open, LIB_W, shelf);
                d.child(
                    div()
                        .relative()
                        .size_full()
                        .flex()
                        .pl(px(left))
                        .pr(px(right))
                        .when(!outside, |d| d.child(div().h_full().flex_none().pt(px(EDGE + above)).pb(px(EDGE + below)).pl(px(EDGE)).pr(px(GAP)).occlude().children(super::touch::steady()).child(rail)))
                        .child(
                            div()
                                .h_full()
                                .flex_none()
                                .pt(px(EDGE))
                                .pb(px(EDGE + space.keys))
                                .occlude()
                                .flex()
                                .flex_col()
                                .child(div().flex_1().min_h_0().child(shelf))
                                .child(div().w_0().min_w_full().flex_none().when(self.lib_open, |d| d.pr(px(EDGE))).flex().flex_col().child(add_card)),
                        )
                        .child(div().relative().flex_1().min_w_0().h_full().flex().child(main).child(side).child(strip).children(toast).children(player)),
                )
            })
            .children(menu)
            .children(dialog)
            .children(self.heroes.overlay())
            .child(super::touch::menus())
    }
}

