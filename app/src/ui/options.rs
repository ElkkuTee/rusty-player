//! Every setting of the app, in one list. The settings pages, the search in them and the quick search all read it.
//! A new setting is one more entry here. Rare ones wait behind "Show more".
use gpui::{AnyElement, Context, SharedString};

use super::Model;
use super::settings::Tab;
use super::shell::Shell;
use super::zoom::px;
use engine::look::{Backdrop, Gap, MINI_SOLID, MiniStyle, POPUP_SECONDS, PopupStyle, Shuffle, Spacing, TEXT_SIZES};
use engine::setup::Step;
use engine::store::{CACHES, FADES, Prefs, ZOOMS};

type Draw = fn(&mut Shell, &Prefs, &mut Context<Shell>) -> AnyElement;

pub(super) enum Kind {
    /// The list writes the name, and this goes to its right.
    Control(Draw),
    /// It draws its whole row, for example because it opens downwards.
    Row(Draw),
}

pub(super) struct Setting {
    pub tab: Tab,
    pub name: &'static str,
    pub about: &'static str,
    /// Other words that people look for.
    pub also: &'static str,
    pub rare: bool,
    pub shown: fn(&Model) -> bool,
    pub kind: Kind,
}

const fn control(tab: Tab, name: &'static str, draw: Draw) -> Setting {
    Setting { tab, name, about: "", also: "", rare: false, shown: always, kind: Kind::Control(draw) }
}

const fn whole(tab: Tab, name: &'static str, draw: Draw) -> Setting {
    Setting { tab, name, about: "", also: "", rare: false, shown: always, kind: Kind::Row(draw) }
}

impl Setting {
    const fn about(mut self, about: &'static str) -> Self {
        self.about = about;
        self
    }

    const fn also(mut self, also: &'static str) -> Self {
        self.also = also;
        self
    }

    const fn rare(mut self) -> Self {
        self.rare = true;
        self
    }

    const fn when(mut self, shown: fn(&Model) -> bool) -> Self {
        self.shown = shown;
        self
    }

    pub fn fits(&self, typed: &str) -> bool {
        let all = format!("{} {} {} {}", self.name, self.about, self.also, self.tab.name()).to_lowercase();
        typed.to_lowercase().split_whitespace().all(|word| all.contains(word))
    }
}

fn always(_: &Model) -> bool {
    true
}

fn on_a_computer(_: &Model) -> bool {
    !engine::mobile()
}

fn on_a_phone(_: &Model) -> bool {
    engine::mobile()
}

fn with_picture(m: &Model) -> bool {
    m.prefs.look.backdrop == Backdrop::Picture && m.prefs.look.picture.is_some()
}

fn can_move(m: &Model) -> bool {
    match m.prefs.look.backdrop {
        Backdrop::Plain => false,
        Backdrop::Picture => m.prefs.look.picture.as_ref().is_some_and(|p| p.moves),
        _ => true,
    }
}

fn picks<T: Copy + PartialEq>(all: &[T], now: T, name: impl Fn(T) -> SharedString) -> Vec<(SharedString, bool, T)> {
    all.iter().map(|&v| (name(v), v == now, v)).collect()
}

/// The choice that is closest to a number that was set freely before.
fn closest(all: &[u16], now: u16) -> u16 {
    all.iter().copied().min_by_key(|v| v.abs_diff(now)).unwrap_or(now)
}

const MINI_SIZES: [(u16, &str); 3] = [(80, "Small"), (100, "Normal"), (125, "Big")];
const MINI_CLEAR: [(u16, &str); 3] = [(MINI_SOLID.1, "Off"), (80, "A little"), (55, "A lot")];

fn named(all: &'static [(u16, &'static str)], now: u16) -> Vec<(SharedString, bool, u16)> {
    let values: Vec<u16> = all.iter().map(|(v, _)| *v).collect();
    let now = closest(&values, now);
    all.iter().map(|&(v, name)| (SharedString::new_static(name), v == now, v)).collect()
}

pub(super) static ALL: &[Setting] = &[
    control(Tab::Look, "Spacing", |s, p, cx| s.pick_control("look-space", picks(&[Spacing::Compact, Spacing::Normal, Spacing::Airy], p.look.spacing, |v| v.name().into()), |p, v| p.look.spacing = v, cx)).also("dense compact airy rows"),
    control(Tab::Look, "Colour from the cover", |s, p, cx| s.switch_control("look-tint", p.look.cover_tint, |p| p.look.cover_tint = !p.look.cover_tint, cx)).also("color song match"),
    control(Tab::Look, "Moving background", |s, p, cx| s.switch_control("look-moving", p.look.moving, |p| p.look.moving = !p.look.moving, cx)).about("Uses about 50 MB more memory").also("animated stars").when(can_move),
    control(Tab::Look, "Text size", |s, p, cx| s.pick_control("look-text", picks(&TEXT_SIZES, p.look.text(), |v| format!("{v}%").into()), |p, v| p.look.text_pct = v, cx)).also("letters bigger smaller").rare(),
    control(Tab::Look, "App size", |s, p, cx| s.pick_control("set-zoom", picks(&ZOOMS, p.zoom(), |v| format!("{v}%").into()), |p, v| p.zoom_pct = v, cx)).also("zoom scale bigger smaller").rare(),
    whole(Tab::Look, "Font", |s, p, cx| s.font_row(p, cx)).also("letters text").rare(),
    whole(Tab::Look, "Background", |s, p, cx| s.backdrop_row(p, cx)).also("stars aurora gradient wallpaper").rare(),
    whole(Tab::Look, "Your picture", |s, p, cx| s.picture_row(p, cx)).also("background wallpaper photo").rare().when(with_picture),
    control(Tab::Look, "Dim the picture", |s, p, cx| s.dim_control(p, cx)).rare().when(with_picture),
    control(Tab::Look, "Blur the picture", |s, p, cx| s.blur_control(p, cx)).rare().when(with_picture),
    control(Tab::Look, "Less movement", |s, p, cx| s.switch_control("look-still", p.look.still, |p| p.look.still = !p.look.still, cx)).also("animation reduce motion").rare(),
    control(Tab::Playing, "Shuffle", |s, p, cx| s.pick_control("set-shuffle", picks(&[Shuffle::Fresh, Shuffle::Random, Shuffle::Rediscover], p.last_shuffle(), |v| v.name().into()), Prefs::choose_shuffle, cx)).also("random mix order fresh rediscover"),
    control(Tab::Playing, "Keep playing when a list ends", |s, p, cx| {
        let turn = |p: &mut Prefs| {
            p.autoplay_off = !p.autoplay_off;
            p.radio_asked = false;
        };
        s.switch_control("set-autoplay", !p.autoplay_off, turn, cx)
    })
    .also("autoplay similar songs radio")
    .when(Model::signed_in),
    control(Tab::Playing, "Fade between your files", |s, p, cx| s.pick_control("set-fade", picks(&FADES, p.fade_seconds, |v| if v == 0 { "Off".into() } else { format!("{v} s").into() }), |p, v| p.fade_seconds = v, cx))
        .about("Spotify doesn't allow it for its songs")
        .also("crossfade mix gapless")
        .when(|m| !m.files.list.is_empty()),
    control(Tab::Playing, "DJ X from Spotify", |s, p, cx| s.switch_control("set-dj", p.dj_x, |p| p.dj_x = !p.dj_x, cx)).about("Shows it under Liked Songs").when(Model::signed_in),
    control(Tab::Mini, "Show above other windows", |s, p, cx| s.switch_control("set-overlay", p.overlay, |p| p.overlay = !p.overlay, cx)).also("overlay on top"),
    control(Tab::Mini, "Hide when a game or film fills the screen", |s, p, cx| s.switch_control("mini-games", !p.mini.over_games, |p| p.mini.over_games = !p.mini.over_games, cx)).also("overlay full screen fullscreen"),
    control(Tab::Mini, "Shape", |s, p, cx| s.pick_control("mini-style", picks(MiniStyle::ALL, p.mini.style, |v| v.name().into()), |p, v| p.mini.style = v, cx)).also("overlay card slim style"),
    control(Tab::Mini, "Size", |s, p, cx| s.pick_control("mini-size", named(&MINI_SIZES, p.mini.size_pct), |p, v| p.mini.size_pct = v, cx)).also("overlay bigger smaller"),
    control(Tab::Mini, "Distance from the edge", |s, p, cx| s.pick_control("mini-gap", picks(&[Gap::None, Gap::Small, Gap::Big], p.mini.gap, |v| v.name().into()), |p, v| p.mini.gap = v, cx)).also("overlay margin gap").rare(),
    control(Tab::Mini, "See-through", |s, p, cx| s.pick_control("mini-solid", named(&MINI_CLEAR, p.mini.solid_pct), |p, v| p.mini.solid_pct = v, cx)).also("overlay opacity transparent").rare(),
    control(Tab::Mini, "Keep the buttons in view", |s, p, cx| s.switch_control("mini-open", p.mini.stay_open, |p| p.mini.stay_open = !p.mini.stay_open, cx)).also("overlay").rare(),
    control(Tab::Mini, "Show the time", |s, p, cx| s.switch_control("mini-time", p.mini.time, |p| p.mini.time = !p.mini.time, cx)).also("overlay").rare(),
    control(Tab::Mini, "Show the volume", |s, p, cx| s.switch_control("mini-volume", p.mini.volume, |p| p.mini.volume = !p.mini.volume, cx)).also("overlay").rare(),
    control(Tab::Mini, "Show the like button", |s, p, cx| s.switch_control("mini-like", p.mini.like, |p| p.mini.like = !p.mini.like, cx)).also("overlay heart").rare(),
    control(Tab::Popups, "Show each new song", |s, p, cx| s.switch_control("set-notify", p.notify_track_change, |p| p.notify_track_change = !p.notify_track_change, cx)).also("notification"),
    control(Tab::Popups, "Popup shape", |s, p, cx| s.pick_control("popup-style", picks(PopupStyle::ALL, p.popup.style, |v| v.name().into()), |p, v| p.popup.style = v, cx)).when(|m| m.prefs.notify_track_change),
    control(Tab::Popups, "Stays for", |s, p, cx| s.pick_control("popup-long", picks(&POPUP_SECONDS, p.popup.seconds(), |v| format!("{v} s").into()), |p, v| p.popup.seconds = v, cx)).also("popup seconds").when(|m| m.prefs.notify_track_change),
    control(Tab::Popups, "Try it", |s, _, cx| s.act_control("popup-try", "Show one", |s, _, cx| s.try_popup(cx), cx)).also("popup test").when(|m| m.prefs.notify_track_change),
    control(Tab::Keys, "Shortcuts inside the app", |s, _, cx| s.act_control("set-shortcuts", "Show", |s, window, cx| s.toggle_keys(window, cx), cx)).about("The ones above work everywhere").also("keyboard keybinds"),
    control(Tab::Keys, "Show shortcuts in menus", |s, p, cx| s.switch_control("set-keys", !p.hide_shortcuts, |p| p.hide_shortcuts = !p.hide_shortcuts, cx)).also("keyboard").rare(),
    control(Tab::Computer, super::settings::START_LABEL, |s, p, cx| s.switch_control("set-start", p.start_with_windows, |p| p.start_with_windows = !p.start_with_windows, cx)).also("autostart startup login").when(on_a_computer),
    control(Tab::Computer, super::settings::TRAY_LABEL, |s, p, cx| s.switch_control("set-tray", p.close_to_tray, |p| p.close_to_tray = !p.close_to_tray, cx)).also("background close").when(on_a_computer),
    control(Tab::Computer, "Save power", |s, p, cx| s.switch_control("set-power", !p.full_power, |p| p.full_power = !p.full_power, cx)).about("Less animation on battery").also("battery laptop").when(on_a_computer),
    control(Tab::Computer, "Full screen", |s, p, cx| s.switch_control("set-full", p.full_screen, |p| p.full_screen = !p.full_screen, cx)).when(on_a_phone),
    control(Tab::Computer, "Keep the screen on", |s, p, cx| s.switch_control("set-lit", p.keep_lit, |p| p.keep_lit = !p.keep_lit, cx)).about("In the player and lyrics").when(on_a_phone),
    control(Tab::Computer, "Save power", |s, p, cx| s.switch_control("set-calm", p.save_battery, |p| p.save_battery = !p.save_battery, cx)).about("Less animation").also("battery").when(on_a_phone),
    control(Tab::Computer, "Find music on this phone", |s, p, cx| s.find_music_control(p, cx)).also("files").when(on_a_phone),
    control(Tab::Computer, "Update by itself", |s, p, cx| s.switch_control("set-auto-update", p.auto_update, |p| p.auto_update = !p.auto_update, cx)).also("automatic updates"),
    control(Tab::Computer, "Version", |s, _, cx| s.update_control(cx)).also("update check new"),
    control(Tab::Computer, "Feedback", |s, _, cx| s.act_control("set-feedback", "Write", Shell::open_feedback, cx)).also("bug idea problem report contact").when(|m| on_a_phone(m) && Shell::takes_feedback()),
    control(Tab::Computer, "Audio cache", |s, p, cx| s.pick_control("set-cache", picks(&CACHES, p.cache(), |v| format!("{} GB", v / 1024).into()), |p, v| p.cache_mb = v, cx)).also("storage space").rare().when(on_a_computer),
    control(Tab::Computer, "Added songs", |s, _, cx| s.songs_size(cx)).also("storage space files").rare().when(on_a_phone),
    control(Tab::Computer, "Saved covers", |s, _, cx| s.covers_control(cx)).also("storage space clear cache").rare().when(on_a_phone),
    control(Tab::Computer, "Licences", |s, _, cx| s.act_control("set-licences", "Show", |s, _, cx| s.show_licences(cx), cx)).also("open source about").rare(),
    whole(Tab::Account, "Spotify", |s, _, cx| s.spotify_row(cx)).also("sign in log in connection"),
    whole(Tab::Account, "Player", |s, _, cx| s.player_row(cx)).also("connection"),
    whole(Tab::Account, "Invite a friend", |s, _, cx| s.invite_row(cx)).also("share code friends").when(|m| m.signed_in() && !m.prefs.with_code),
    whole(Tab::Account, "Client ID", |s, _, cx| s.connection_row(Step::ClientId, "Client ID", "Change", cx)).also("spotify developer app").rare().when(connected),
    whole(Tab::Account, "Player key", |s, _, cx| s.connection_row(Step::Key, "Player key", "Change", cx)).also("soloist").rare().when(|m| on_a_computer(m) && connected(m)),
    control(Tab::Account, "Start over", |s, _, cx| s.forget_control(cx)).about("Signs you out and deletes your settings").also("log out sign out delete reset").rare(),
];

fn connected(m: &Model) -> bool {
    !(m.door() == super::setup::Door::App && m.open_step().is_some())
}

/// Bigger parts of a page, which the searches find too.
pub(super) const PARTS: [(&str, &str, Tab); 6] = [
    ("Layout", "calm library stage liquid glass tiles design", Tab::Look),
    ("Theme", "colours colors dark light daylight", Tab::Look),
    ("Equalizer", "bass treble sound", Tab::Sound),
    ("Place of the mini player", "overlay corner position", Tab::Mini),
    ("Place of the popup", "corner position notification", Tab::Popups),
    ("Global shortcuts", "keyboard keybinds keys", Tab::Keys),
];

pub(super) fn part_shown(tab: Tab) -> bool {
    Tab::all().any(|t| t == tab)
}

/// The settings that make sense on this device right now.
pub(super) fn shown(m: &Model) -> impl Iterator<Item = &'static Setting> + '_ {
    ALL.iter().filter(|s| part_shown(s.tab) && (s.shown)(m))
}

pub(super) fn names(m: &Model) -> Vec<(&'static str, &'static str)> {
    let parts = PARTS.iter().filter(|(.., tab)| part_shown(*tab)).map(|(name, _, tab)| (*name, tab.name()));
    parts.chain(shown(m).map(|s| (s.name, s.tab.name()))).collect()
}

impl Shell {
    pub(super) fn act_control(&mut self, id: &'static str, text: &'static str, act: fn(&mut Self, &mut gpui::Window, &mut Context<Self>), cx: &mut Context<Self>) -> AnyElement {
        use gpui::prelude::*;
        super::setup::quiet_button(id, text).debug_selector(move || id.into()).self_center().min_h(px(40.)).on_click(cx.listener(move |this, _, window, cx| act(this, window, cx))).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_have_short_names_that_nothing_else_has() {
        let mut seen = std::collections::HashSet::new();
        for s in ALL {
            assert!(s.name.chars().count() <= 42, "{} is too long for a phone", s.name);
            assert!(s.about.chars().count() <= 48 && !s.about.ends_with('.'), "{}: {}", s.name, s.about);
            // The same setting may work in another way on a phone.
            assert!(seen.insert((s.name, s.shown as usize)), "{} is there twice", s.name);
        }
    }

    #[test]
    fn people_find_a_setting_by_other_words_too() {
        let found = |typed: &str| ALL.iter().filter(|s| s.fits(typed)).map(|s| s.name).collect::<Vec<_>>();
        assert!(found("zoom").contains(&"App size"));
        assert!(found("overlay opacity").contains(&"See-through"));
        assert!(found("LOG OUT").contains(&"Start over"));
        assert!(found("nonsense").is_empty());
    }

    #[test]
    fn a_number_from_before_shows_as_the_closest_choice() {
        assert_eq!(closest(&[80, 100, 125], 90), 80);
        assert_eq!(closest(&[80, 100, 125], 140), 125);
    }
}
