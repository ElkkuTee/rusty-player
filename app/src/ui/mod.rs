#[cfg(not(target_os = "macos"))]
macro_rules! command {
    () => {
        "Ctrl"
    };
}
#[cfg(target_os = "macos")]
macro_rules! command {
    () => {
        "Cmd"
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! option {
    () => {
        "Alt"
    };
}
#[cfg(target_os = "macos")]
macro_rules! option {
    () => {
        "Option"
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! primary {
    ($key:literal) => {
        concat!("ctrl-", $key)
    };
}
#[cfg(target_os = "macos")]
macro_rules! primary {
    ($key:literal) => {
        concat!("cmd-", $key)
    };
}

pub mod add;
mod covers;
pub mod dialog;
pub mod dj;
mod drifting;
mod dial;
mod homes;
mod layouts;
mod player_looks;
mod quick;
mod equalizer;
mod feedback;
mod device;
mod files;
mod hand;
mod phone;
mod sheets;
mod room;
mod rows;
mod touch;
mod ways;
mod welcome;
mod following;
pub mod jam;
mod keybinds;
pub mod keys;
pub mod leave;
pub mod library;
mod look;
pub mod menu;
pub mod overlay;
pub mod pages;
pub mod pills;
pub mod hero;
mod lyrics;
mod mixing;
mod options;
mod motion;
mod picture;
mod sky;
mod sleep;
pub mod search;
mod picks;
pub mod player_bar;
mod popup;
mod player_login;
mod playing;
pub mod shell;
pub mod scroll;
pub mod settings;
pub mod setup;
pub mod side;
pub mod stage;
mod starting;
pub mod stuck;
pub mod text_input;
pub mod theme;
pub mod tracks;
mod update;
pub mod zoom;
#[cfg(test)]
mod window_tests;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, Div, Image, ImageFormat, IntoElement, ParentElement, Pixels, Rgba, Styled, div, img,
    svg,
};
use zoom::px;

use engine::backend::{Msg, Request};
use covers::{COVER_SWEEP, Covers};
use engine::nav::{History, Route};
use engine::player::{Command, Event};
use engine::player::soloist::Update;
use engine::state::Playback;
use engine::player::Position;
use engine::web_api::player::{Device, Remote};
use engine::web_api::library::{Card, Home, Library, Me, PageData, Profile, SearchResults, Track};

const PENDING_PLAYLIST: &str = "spotify:playlist:pending:";

fn hide_unliked(page: &mut PageData, unliked: &mut HashMap<String, (usize, Track)>) {
    unliked.retain(|uri, _| page.remove_track(uri).is_some() || !page.complete);
}

fn merge_library(old: Option<&Library>, mut new: Library, deleting: &mut HashSet<String>) -> Library {
    deleting.retain(|uri| new.playlists.iter().any(|c| &c.uri == uri));
    new.playlists.retain(|c| !deleting.contains(&c.uri));
    if let Some(old) = old {
        let pending = old.playlists.iter().filter(|c| c.uri.starts_with(PENDING_PLAYLIST)).cloned();
        new.playlists.splice(0..0, pending);
    }
    new
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SideTab {
    #[default]
    Playing,
    Queue,
    Recent,
}

/// Something a menu asks of the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ask {
    Equalizer,
    FullScreen,
}

const NOTICE_LETTERS_A_SECOND: u64 = 12;
const VOLUME_ECHOES: std::time::Duration = std::time::Duration::from_secs(2);

pub struct Model {
    pub playback: Playback,
    pub me: Option<Me>,
    pub library: Option<Library>,
    pub pages: HashMap<Route, PageData>,
    pub page_errors: HashMap<Route, String>,
    pub home: Option<Home>,
    pub home_error: Option<String>,
    pub profile: Option<Profile>,
    pub profile_error: Option<String>,
    pub search: Option<(String, SearchResults)>,
    pub saved: HashMap<String, bool>,
    pub history: History,
    pub notice: Option<String>,
    pub side_open: bool,
    pub devices_open: bool,
    deaf_since: Option<Instant>,
    stuck: stuck::Stuck,
    waiting: Option<player_login::Waiting>,
    on_phone: engine::backend::OnPhone,
    pub settings_tab: settings::Tab,
    pub add_open: bool,
    dismissed: Option<(gpui::Point<gpui::Pixels>, std::time::Instant)>,
    in_playlist: HashSet<(String, String)>,
    pub window_active: bool,
    pending_seq: u32,
    cancelled: HashSet<String>,
    deleting: HashSet<String>,
    unliked: HashMap<String, (usize, Track)>,
    pub gone: Vec<(Route, usize, Track)>,
    changes: HashMap<String, following::Change>,
    side_for_sheet: bool,
    pub go_to: Option<Route>,
    asked: Option<Ask>,
    /// Only the song is shown, over the whole window.
    pub song_only: bool,
    pub unmute_to: Option<u8>,
    volume_asked: Option<Instant>,
    pub side_tab: SideTab,
    pub prefs: engine::store::Prefs,
    pub overlay_shown: bool,
    /// Something fills the whole screen, so the mini player makes room.
    pub overlay_away: bool,
    popup: popup::Waiting,
    sleep: Option<sleep::Sleep>,
    update: update::State,
    feedback: feedback::State,
    /// How the feedback went, until someone was told.
    feedback_news: Option<&'static str>,
    pub remote: Option<Remote>,
    pub devices: Vec<Device>,
    pub devices_error: Option<String>,
    pub held: engine::queue::Queue,
    pub jam: Option<engine::jam::api::Jam>,
    pub jam_error: Option<String>,
    pub jam_signing_in: bool,
    pub jam_offer: Option<(String, Option<String>)>,
    pub jam_h: std::rc::Rc<std::cell::Cell<f32>>,
    pub jam_people_open: bool,
    jam_links_seen: HashSet<String>,
    jam_then_add: Option<String>,
    radio_for: Option<starting::Radio>,
    /// The last song of a list that is over, while the app looks for more.
    ended: Option<String>,
    starting: Option<starting::Starting>,
    skipping: Option<starting::Skipping>,
    /// What the person started last, with the songs around it.
    list: Option<engine::start::Order>,
    orders: u64,
    mixing: mixing::Mixing,
    /// Drift looks for its first songs.
    tuning: Option<drifting::Drift>,
    switching_genre: Option<Instant>,
    members: HashMap<String, (String, HashSet<String>)>,
    notice_seq: u64,
    pub covers: Covers,
    tints: HashMap<String, Option<Rgba>>,
    lyrics: HashMap<String, engine::lyrics::Found>,
    sweeper: Option<gpui::Task<()>>,
    pub setup: setup::State,
    pub files: files::Files,
    space: device::Space,
    requests: async_channel::Sender<Request>,
}

pub use engine::now_ms;

fn image_format(bytes: &[u8]) -> ImageFormat {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => ImageFormat::Png,
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => ImageFormat::Webp,
        [b'G', b'I', b'F', ..] => ImageFormat::Gif,
        _ => ImageFormat::Jpeg,
    }
}

impl Model {
    pub fn new(requests: async_channel::Sender<Request>) -> Self {
        let prefs = engine::store::Prefs::load();
        engine::files::player::fade(prefs.fade_seconds);
        Self {
            playback: Playback::default(),
            me: None,
            library: None,
            pages: HashMap::new(),
            page_errors: HashMap::new(),
            home: None,
            home_error: None,
            profile: None,
            profile_error: None,
            search: None,
            saved: HashMap::new(),
            history: History::default(),
            notice: None,
            side_open: false,
            devices_open: false,
            deaf_since: None,
            stuck: Default::default(),
            waiting: None,
            on_phone: Default::default(),
            settings_tab: Default::default(),
            add_open: false,
            dismissed: None,
            in_playlist: HashSet::new(),
            window_active: true,
            pending_seq: 0,
            cancelled: HashSet::new(),
            deleting: HashSet::new(),
            unliked: HashMap::new(),
            gone: Vec::new(),
            changes: Default::default(),
            side_for_sheet: false,
            go_to: None,
            asked: None,
            song_only: false,
            unmute_to: None,
            volume_asked: None,
            side_tab: SideTab::default(),
            prefs,
            overlay_shown: false,
            overlay_away: false,
            popup: Default::default(),
            sleep: None,
            update: Default::default(),
            feedback: Default::default(),
            feedback_news: None,
            remote: None,
            devices: Vec::new(),
            devices_error: None,
            held: Default::default(),
            jam: None,
            jam_error: None,
            jam_signing_in: false,
            jam_offer: None,
            jam_h: Default::default(),
            jam_people_open: false,
            jam_links_seen: HashSet::new(),
            jam_then_add: None,
            radio_for: None,
            ended: None,
            starting: None,
            skipping: None,
            list: None,
            orders: 0,
            mixing: mixing::Mixing::load(),
            tuning: None,
            switching_genre: None,
            members: HashMap::new(),
            notice_seq: 0,
            covers: Covers::default(),
            tints: HashMap::new(),
            lyrics: HashMap::new(),
            sweeper: None,
            setup: Default::default(),
            files: Default::default(),
            space: Default::default(),
            requests,
        }
    }

    pub fn request(&self, r: Request) {
        let _ = self.requests.try_send(r);
    }

    pub fn queue_add(&mut self, item: engine::queue::Held) {
        if self.plays_files() {
            self.send([Command::AddToQueue { uri: item.uri }]);
            return;
        }
        if self.jam_live() {
            self.jam_do(engine::jam::worker::Action::Add(item.uri));
            return;
        }
        self.held.push(item);
        self.feed_queue();
    }

    pub fn feed_queue(&mut self) {
        if self.plays_files() {
            return;
        }
        self.sync_queue();
        let now = now_ms();
        let duration = self.playback.duration_ms();
        if !self.playback.playing() || duration <= 0. {
            return;
        }
        let remaining = duration - self.playback.position_at(now);
        let current = self.playback.uri().map(str::to_owned);
        match self.held.due(remaining, current.as_deref(), now) {
            Some(uri) => self.send([Command::AddToQueue { uri }]),
            None => self.feed_mix(remaining, now),
        }
    }

    fn sync_queue(&mut self) {
        if self.plays_files() {
            return;
        }
        let now = now_ms();
        let upcoming: Vec<&str> = self.playback.upcoming.iter().map(|q| q.item.uri.as_str()).collect();
        let skips = self.held.ready_skips(&upcoming, now);
        self.held.sync(self.playback.uri(), &upcoming, now);
        self.skip(skips);
    }

    pub fn skip_next(&mut self) {
        self.forget_start();
        if self.plays_files() {
            self.send([Command::SkipNext]);
            return;
        }
        if self.held.is_skipping() {
            self.held.add_skips(1);
            return;
        }
        let current = self.playback.uri().map(str::to_owned);
        match self.held.for_skip(current.as_deref(), now_ms()) {
            Some(uri) => {
                self.held.add_skips(1);
                self.send([Command::AddToQueue { uri }]);
            }
            None if self.skip_in_mix() => {}
            None => self.skip(1),
        }
    }

    pub fn jump_held(&mut self, index: usize) {
        self.forget_start();
        let current = self.playback.uri().map(str::to_owned);
        if let Some(uri) = self.held.jump(index, current.as_deref(), now_ms()) {
            self.send([Command::AddToQueue { uri }]);
        }
    }

    pub fn skip_to(&mut self, index: usize) {
        if index >= self.next_up().len() {
            return;
        }
        self.forget_start();
        if self.jump_in_mix(index) {
            return;
        }
        if !self.starts_far(index) {
            self.skip(index + 1);
        }
        let shown = self.playback.upcoming.len();
        self.playback.upcoming.drain(..(index + 1).min(shown));
    }

    pub fn check_saved(&mut self, uri: String) {
        if engine::files::is_file(&uri) {
            return;
        }
        match self.saved.get(&uri) {
            Some(&saved) => {
                if self.playback.uri() == Some(uri.as_str()) {
                    self.playback.saved = Some(saved);
                }
            }
            None => self.request(Request::CheckSaved(uri)),
        }
    }

    pub fn play_in(&mut self, context: Option<String>, uris: Vec<String>, track: String) {
        self.forget_start();
        if self.play_file(context.as_deref(), &uris, &track) {
            return;
        }
        if self.needs_setup() {
            return;
        }
        if !self.player_ready() {
            self.hold_song(context, uris, track);
            return;
        }
        let lone = context.is_none() && uris.len() == 1 && uris[0] == track;
        // Spotify refuses this search from Android. More by the artist comes after the song there.
        if lone && !engine::mobile() && !self.prefs.autoplay_off && !self.jam_live() {
            let sign_in = !self.prefs.radio_asked;
            if sign_in {
                self.prefs.radio_asked = true;
                self.prefs.save();
            }
            self.ask_radio(track, sign_in);
            return;
        }
        self.order(context, uris, track);
    }

    fn radio_arrived(&mut self, track: String, playlist: Option<String>) {
        if self.radio_for.as_ref().is_none_or(|r| r.track != track) {
            return;
        }
        self.radio_for = None;
        self.order(playlist, vec![track.clone()], track);
    }

    /// The player knows at once whether it is the active device. The Web API can be half a minute behind.
    fn plays_here(&self) -> bool {
        let p = &self.playback;
        !self.plays_files() && p.is_active && p.health == engine::player::Health::Running && p.logged_in == Some(true)
    }

    fn apply_remote(&mut self, r: Option<Remote>) {
        if self.plays_files() {
            return;
        }
        let r = r.filter(|r| engine::MOBILE || !self.playback.is_this_device(&r.device) && !self.plays_here());
        let was = self.remote.is_some();
        if let Some(r) = &r {
            let p = &mut self.playback;
            let changed = p.item.as_ref().map(|i| &i.uri) != r.item.as_ref().map(|i| &i.uri);
            p.status = r.status;
            p.item = r.item.clone();
            p.position = Position { timestamp_ms: now_ms(), ..r.position };
            p.shuffle = r.options.shuffle;
            p.repeat = r.options.repeat;
            p.upcoming = r.upcoming.clone();
            if let Some(v) = r.volume
                && !self.volume_asked.is_some_and(|t| t.elapsed() < VOLUME_ECHOES)
            {
                p.volume = v;
            }
            if changed {
                p.saved = None;
                if let Some(uri) = p.uri().map(str::to_owned) {
                    self.check_saved(uri);
                }
                self.tell(popup::Say::Song);
            }
            self.mix_moved();
            self.sync_queue();
        } else if was {
            if engine::mobile() {
                // The player lost its song, and the music with it.
                let position_ms = self.heard().1;
                self.playback.position = Position { position_ms, timestamp_ms: now_ms(), ..self.playback.position };
                self.playback.status = engine::player::Status::Paused;
            }
            self.send([Command::GetState]);
        }
        self.remote = r;
    }

    pub fn cover(&mut self, url: Option<&str>) -> Option<Arc<Image>> {
        let url = url?;
        if let Some(i) = self.covers.get(url, Instant::now()) {
            return Some(i);
        }
        if self.covers.request(url) {
            self.request(Request::Cover(url.to_owned()));
        }
        None
    }

    pub fn tint(&mut self, url: Option<&str>, cx: &mut Context<Self>) -> Option<Rgba> {
        let url = url?;
        if let Some(&known) = self.tints.get(url) {
            return known;
        }
        let image = self.cover(Some(url))?;
        let url = url.to_owned();
        self.tints.insert(url.clone(), None);
        cx.spawn(async move |this, cx| {
            let tint = cx.background_executor().spawn(async move { engine::tint::of(&image.bytes).map(|[r, g, b]| Rgba { r, g, b, a: 1. }) }).await;
            this.update(cx, |m, cx| {
                m.tints.insert(url, tint);
                cx.notify();
            })
            .ok();
        })
        .detach();
        None
    }

    pub fn want_lyrics(&mut self) -> Option<engine::lyrics::Found> {
        use engine::lyrics::{Found, Song};
        let seconds = (self.front_long() / 1000.).round() as u64;
        let item = self.front()?;
        if let Some(found) = self.lyrics.get(&item.uri) {
            return Some(found.clone());
        }
        if item.name().is_empty() || seconds == 0 {
            return Some(Found::Looking);
        }
        let song = Song {
            uri: item.uri.clone(),
            title: item.name().to_owned(),
            artist: item.lead_artist().to_owned(),
            album: item.album().to_owned(),
            seconds,
        };
        self.lyrics.insert(song.uri.clone(), Found::Looking);
        self.request(Request::Lyrics(song));
        Some(Found::Looking)
    }

    pub fn toggle_lyrics(&mut self) {
        if *self.history.current() == Route::Lyrics {
            self.history.back();
            self.go_to = Some(self.history.current().clone());
        } else {
            self.lyrics.retain(|_, found| *found != engine::lyrics::Found::Failed);
            self.go_to = Some(Route::Lyrics);
        }
    }

    fn sweep_covers(&mut self, now: Instant, cx: &mut Context<Self>) {
        let images = self.covers.sweep(now);
        let Some(window) = cx.windows().first().copied() else { return };
        let _ = window.update(cx, |_, window, cx| {
            for image in images {
                if let Some(picture) = image.clone().get_render_image(window, cx) {
                    cx.drop_image(picture, Some(window));
                }
                image.remove_asset(cx);
            }
        });
    }

    fn start_sweeping(&mut self, cx: &mut Context<Self>) {
        self.sweeper.get_or_insert_with(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(COVER_SWEEP).await;
                    if this.update(cx, |m, cx| m.sweep_covers(Instant::now(), cx)).is_err() {
                        break;
                    }
                }
            })
        });
    }

    pub fn signed_in(&self) -> bool {
        self.playback.signed_in == Some(true)
    }

    pub fn navigate(&mut self, route: Route) {
        if self.history.push(route) {
            self.load_current();
        }
    }

    pub fn load_current(&mut self) {
        self.fx_changed();
        let route = self.history.current().clone();
        match &route {
            Route::Home => self.request(Request::LoadHome),
            Route::Library | Route::Drift | Route::NextUp | Route::Search(_) | Route::Settings | Route::Lyrics => {}
            Route::Profile => {
                self.profile_error = None;
                self.request(Request::LoadProfile);
            }
            r => {
                self.load_page(r);
                if !matches!(r, Route::Liked)
                    && let Some(uri) = self.pages.get(r).map(|p| p.header.uri.clone())
                {
                    self.check_saved(uri);
                }
            }
        }
    }

    pub fn load_page(&mut self, route: &Route) {
        if matches!(route, Route::Files(_)) {
            self.show_files(route);
            return;
        }
        self.page_errors.remove(route);
        if !self.pages.get(route).is_some_and(|p| p.complete) || matches!(route, Route::Liked | Route::Playlist(_)) {
            self.request(Request::LoadPage(route.clone()));
        }
    }

    pub fn is_saved(&self, uri: &str) -> bool {
        let listed = || self.pages.get(&Route::Liked).is_some_and(|p| p.has_track(uri));
        self.saved.get(uri).copied().unwrap_or_else(listed)
    }

    pub fn toggle_saved(&mut self, uri: String) {
        let now = !self.is_saved(&uri);
        self.set_saved(uri, now);
    }

    pub fn set_saved(&mut self, uri: String, now: bool) {
        if engine::files::is_file(&uri) {
            return;
        }
        self.saved.insert(uri.clone(), now);
        if self.playback.uri() == Some(uri.as_str()) {
            self.playback.saved = Some(now);
        }
        if now {
            let track = self.unliked.remove(&uri).map(|(_, t)| t).or_else(|| self.known_track(&uri));
            if let (Some(t), Some(page)) = (track, self.pages.get_mut(&Route::Liked))
                && !page.has_track(&uri)
            {
                page.put_track(0, t);
            }
        } else {
            self.list_liked(&uri, false);
        }
        self.list_card(&uri, now);
        self.request(Request::SetSaved(uri, now));
    }

    fn list_liked(&mut self, uri: &str, saved: bool) {
        if !saved {
            let gone = self.drop_track(&Route::Liked, uri);
            self.unliked.extend(gone.map(|gone| (uri.to_owned(), gone)));
        } else if let (Some((at, track)), Some(page)) = (self.unliked.remove(uri), self.pages.get_mut(&Route::Liked)) {
            page.put_track(at, track);
        }
    }

    fn drop_track(&mut self, route: &Route, uri: &str) -> Option<(usize, Track)> {
        let (at, track) = self.pages.get_mut(route)?.remove_track(uri)?;
        if self.history.current() == route {
            self.gone.push((route.clone(), at, track.clone()));
        }
        Some((at, track))
    }

    pub fn toggle_mute(&mut self) -> Command {
        let v = match self.unmute_to.take() {
            Some(v) if self.playback.volume == 0 => v,
            _ => {
                self.unmute_to = Some(self.playback.volume.max(1));
                0
            }
        };
        self.playback.volume = v;
        self.volume_asked = Some(Instant::now());
        Command::SetVolume { volume: v }
    }

    pub fn set_volume(&mut self, volume: u8, settled: bool) {
        let changed = std::mem::replace(&mut self.playback.volume, volume) != volume;
        self.unmute_to = None;
        self.volume_asked = Some(Instant::now());
        if if self.remote.is_some() { settled } else { changed } {
            self.send([Command::SetVolume { volume }]);
        }
    }

    pub fn remember_search(&mut self, q: &str) {
        self.prefs.remember_search(q);
        self.prefs.save();
    }

    pub fn forget_search(&mut self, q: &str) {
        self.prefs.forget_search(q);
        self.prefs.save();
    }

    pub fn toggle_pin(&mut self, uri: &str) {
        self.prefs.toggle_pin(uri);
        self.prefs.save();
    }

    pub fn toggle_devices(&mut self) {
        if self.devices_open {
            self.close_devices();
            return;
        }
        self.devices_open = true;
        self.open_side_for_sheet();
        self.request(Request::LoadDevices);
    }

    pub fn dismiss_at(&mut self, at: gpui::Point<gpui::Pixels>) {
        self.dismissed = Some((at, std::time::Instant::now()));
    }

    pub fn just_dismissed(&mut self, click: &gpui::ClickEvent) -> bool {
        let Some((at, when)) = self.dismissed.take() else { return false };
        when.elapsed() < Duration::from_secs(5) && matches!(click, gpui::ClickEvent::Mouse(e) if e.down.position == at)
    }

    pub fn close_devices(&mut self) {
        self.devices_open = false;
        self.close_side_for_sheet();
    }

    fn open_side_for_sheet(&mut self) {
        if !self.side_open && !layouts::floats() {
            self.side_open = true;
            self.side_for_sheet = true;
        }
    }

    fn close_side_for_sheet(&mut self) {
        if std::mem::take(&mut self.side_for_sheet) {
            self.side_open = false;
        }
    }

    pub fn close_side(&mut self) {
        self.side_open = false;
        self.devices_open = false;
        self.side_for_sheet = false;
    }

    pub fn show_side(&mut self, tab: SideTab) {
        self.side_for_sheet = false;
        if self.side_open && self.side_tab == tab {
            self.side_open = false;
        } else {
            self.side_open = true;
            self.side_tab = tab;
            if tab == SideTab::Recent {
                self.request(Request::LoadHome);
            }
        }
    }

    pub fn ask(&mut self, what: Ask) {
        self.asked = Some(what);
    }

    /// Whether the person sees which songs come next.
    pub fn next_shown(&self) -> bool {
        if room::phone() {
            return self.side_open && self.side_tab == SideTab::Queue;
        }
        match layouts::kind() {
            layouts::Kind::Library if layouts::next_fits() => !self.prefs.next_away,
            layouts::Kind::Library | layouts::Kind::Stage => *self.history.current() == Route::NextUp,
            layouts::Kind::Tiles => true,
            layouts::Kind::Calm | layouts::Kind::Glass => self.side_open && self.side_tab == SideTab::Queue,
        }
    }

    pub fn toggle_next(&mut self) {
        if room::phone() {
            return self.show_side(SideTab::Queue);
        }
        match layouts::kind() {
            layouts::Kind::Library if layouts::next_fits() => {
                self.prefs.next_away = !self.prefs.next_away;
                self.prefs.save();
            }
            layouts::Kind::Library | layouts::Kind::Stage => self.go_to = Some(Route::NextUp),
            layouts::Kind::Tiles => {}
            layouts::Kind::Calm | layouts::Kind::Glass => self.show_side(SideTab::Queue),
        }
    }

    /// The cover of the player leads to the song: in the side panel, or alone in the window.
    pub fn show_song(&mut self) {
        if layouts::shows_next() { self.song_only = true } else { self.show_side(SideTab::Playing) }
    }

    pub fn open_jam(&mut self) {
        if !self.devices_open {
            self.toggle_devices();
        }
        if self.jam.is_none() {
            self.start_jam(None);
        }
    }

    pub fn context_name(&self) -> Option<String> {
        // Spotify gets the songs of a mixed list one by one, so only the app knows where they come from.
        if let Some(mix) = self.mixing.mix.as_ref().filter(|_| self.mixing.drift.is_none()) {
            return mix.list.as_deref().and_then(|l| self.list_words(l)).map(|(name, _)| name);
        }
        let c = self.playback.context.as_ref()?;
        if !c.name().is_empty() {
            return Some(c.name().to_owned());
        }
        let lib = self.library.as_ref();
        let from_lib = lib.and_then(|l| l.playlists.iter().chain(&l.albums).chain(&l.artists).find(|x| x.uri == c.uri));
        let from_page = self.pages.values().find(|p| p.header.uri == c.uri).map(|p| p.header.title.clone());
        from_lib.map(|x| x.name.clone()).or(from_page)
    }

    pub fn my_playlists(&self) -> Vec<Card> {
        let me = self.me.as_ref().map(|m| m.id.as_str());
        self.library
            .as_ref()
            .map(|l| l.playlists.iter().filter(|c| c.owner_id.as_deref() == me && me.is_some()).cloned().collect())
            .unwrap_or_default()
    }

    pub fn is_mine(&self, owner_id: Option<&str>) -> bool {
        owner_id.is_some() && self.me.as_ref().map(|m| m.id.as_str()) == owner_id
    }

    pub fn rename_playlist(&mut self, uri: &str, name: Option<&str>, description: Option<&str>) {
        if let Some(n) = name {
            for c in self.library.iter_mut().flat_map(|l| l.playlists.iter_mut()).filter(|c| c.uri == uri) {
                c.name = n.to_owned();
            }
        }
        for p in self.pages.values_mut().filter(|p| p.header.uri == uri) {
            if let Some(n) = name {
                p.header.title = n.to_owned();
            }
            if let Some(d) = description {
                p.header.description = d.to_owned();
            }
        }
    }

    pub fn set_public(&mut self, uri: &str, public: bool) {
        for c in self.library.iter_mut().flat_map(|l| l.playlists.iter_mut()).filter(|c| c.uri == uri) {
            c.public = Some(public);
        }
        let changes = engine::web_api::library::PlaylistChanges { public: Some(public), ..Default::default() };
        self.request(Request::UpdatePlaylist(uri.to_owned(), changes));
    }

    pub fn delete_playlist(&mut self, uri: &str) {
        if let Some(l) = self.library.as_mut() {
            if uri.starts_with(PENDING_PLAYLIST) {
                if let Some(c) = l.playlists.iter().find(|c| c.uri == uri) {
                    self.cancelled.insert(c.name.clone());
                }
                l.playlists.retain(|c| c.uri != uri);
                return;
            }
            l.playlists.retain(|c| c.uri != uri);
        }
        self.deleting.insert(uri.to_owned());
        if Route::from_uri(uri).as_ref() == Some(self.history.current()) {
            self.go_to = Some(Route::Home);
        }
        self.request(Request::DeletePlaylist(uri.to_owned()));
    }

    pub fn next_playlist_name(&self) -> String {
        format!("My Playlist #{}", self.my_playlists().len() + 1)
    }

    fn ask_members(&mut self) {
        let wanted: Vec<(String, String)> = self
            .my_playlists()
            .into_iter()
            .filter_map(|c| Some((c.uri, c.snapshot?)))
            .filter(|(uri, snap)| self.members.get(uri).is_none_or(|(known, _)| known != snap))
            .collect();
        if wanted.is_empty() {
            return;
        }
        for (uri, snap) in &wanted {
            let set = self.members.remove(uri).map(|(_, s)| s).unwrap_or_default();
            self.members.insert(uri.clone(), (snap.clone(), set));
        }
        self.request(Request::Members(wanted));
    }

    fn members_arrived(&mut self, playlist: String, uris: Vec<String>) {
        if let Some(entry) = self.members.get_mut(&playlist) {
            entry.1 = uris.into_iter().collect();
        }
    }

    pub fn in_playlist(&self, playlist: &str, track: &str) -> bool {
        self.in_playlist.contains(&(playlist.to_owned(), track.to_owned()))
            || self.members.get(playlist).is_some_and(|(_, s)| s.contains(track))
            || Route::from_uri(playlist)
                .and_then(|r| self.pages.get(&r))
                .is_some_and(|p| p.has_track(track))
    }

    pub fn toggle_in_playlist(&mut self, playlist: &str, name: &str, track: &str) {
        let key = (playlist.to_owned(), track.to_owned());
        if self.in_playlist(playlist, track) {
            self.in_playlist.remove(&key);
            if let Some((_, s)) = self.members.get_mut(playlist) {
                s.remove(track);
            }
            if let Some(route) = Route::from_uri(playlist) {
                self.drop_track(&route, track);
            }
            self.request(Request::RemoveFromPlaylist { playlist: key.0, uris: vec![key.1], back: Vec::new() });
        } else {
            self.in_playlist.insert(key.clone());
            self.request(Request::AddToPlaylist { playlist: key.0, name: name.to_owned(), uris: vec![key.1] });
        }
    }

    pub fn create_playlist(&mut self, uris: Vec<String>) {
        let name = self.next_playlist_name();
        self.pending_seq += 1;
        if let (Some(lib), Some(me)) = (self.library.as_mut(), self.me.as_ref()) {
            lib.playlists.insert(
                0,
                Card {
                    uri: format!("{PENDING_PLAYLIST}{}", self.pending_seq),
                    name: name.clone(),
                    subtitle: format!("Playlist · {}", me.name),
                    owner_id: Some(me.id.clone()),
                    ..Card::default()
                },
            );
        }
        self.request(Request::CreatePlaylist { name, uris });
    }

    pub fn remove_from_playlist(&mut self, route: &Route, uri: &str) {
        let Some(playlist) = self.pages.get(route).map(|p| p.header.uri.clone()) else { return };
        self.drop_track(route, uri);
        self.request(Request::RemoveFromPlaylist { playlist, uris: vec![uri.to_owned()], back: Vec::new() });
    }

    pub fn handle(&mut self, msg: Msg, cx: &mut Context<Self>) {
        match msg {
            Msg::Player(Update::Event(ev)) => {
                let Some(ev) = self.spotify_event(ev) else { return };
                let volume = self.playback.volume;
                let tells_volume = matches!(ev, Event::PlaybackState(_) | Event::VolumeChanged { .. });
                if let Event::Error { message } = &ev {
                    self.player_complains(message, cx);
                }
                let had = self.plays_here();
                self.resume_after_restart(&ev);
                let changed = self.playback.apply(ev);
                if self.playback.logged_in == Some(true) {
                    self.setup.tried_again = false;
                }
                match self.plays_here() {
                    true => self.remote = None,
                    false if had => self.request(Request::LookRemote),
                    false => {}
                }
                self.play_waiting();
                self.see_start();
                self.see_skip();
                self.see_dj();
                self.seek_after_restart();
                if tells_volume && self.volume_asked.is_some_and(|t| t.elapsed() < VOLUME_ECHOES) {
                    self.playback.volume = volume;
                }
                self.mix_moved();
                self.sync_queue();
                if changed {
                    self.tell(popup::Say::Song);
                    if self.signed_in()
                        && let Some(uri) = self.playback.uri()
                    {
                        self.check_saved(uri.to_owned());
                    }
                }
            }
            Msg::OnPhone(now) => self.on_phone = now,
            Msg::File(event) => self.file_event(event, cx),
            Msg::Files(list) => self.files_arrived(list),
            Msg::FilesAdded { new, unreadable } => self.files_added(new, unreadable, cx),
            Msg::FilesFound(new) => self.files_found(new, cx),
            Msg::Storage(space) => self.space = device::Space::Known(space),
            Msg::Player(Update::Health(h)) => {
                if h == engine::player::Health::Starting {
                    (self.playback.logged_in, self.playback.is_active) = (None, false);
                    self.playback.other_account = false;
                }
                self.playback.health = h;
                if self.needs_setup() {
                    self.waiting = None;
                }
            }
            Msg::DriftSongs { genre, songs, last } => self.drift_songs(genre, songs, last, cx),
            Msg::GenreSwitched(switched) => self.genre_switched(switched, cx),
            Msg::Started(id) => self.started(id),
            Msg::NotStarted(id, text) => self.not_started(id, text, cx),
            Msg::Player(Update::OtherAccount(other)) => self.other_account(other, cx),
            Msg::Player(Update::PairingEnded(why)) => {
                self.pairing_ended(why, cx);
            }
            Msg::PlayerSignInFailed => self.playback.pairing_ended = true,
            Msg::Lyrics(uri, found) => {
                self.lyrics.insert(uri, found);
            }
            Msg::Cover(url, bytes) => {
                let format = image_format(&bytes);
                self.covers.put(url, Arc::new(Image::from_bytes(format, bytes)), Instant::now());
                self.start_sweeping(cx);
            }
            Msg::Auth { signed_in, error } => {
                let was = self.signed_in();
                let by_hand = std::mem::take(&mut self.setup.signing_in);
                self.playback.signed_in = Some(signed_in);
                self.playback.auth_error = error.map(|e| self.explain_sign_in(e));
                if by_hand && signed_in {
                    self.signed_in_by_hand();
                }
                if was && !signed_in {
                    self.me = None;
                    self.library = None;
                    self.home = None;
                    self.profile = None;
                    self.pages.retain(|route, _| matches!(route, Route::Files(_)));
                    self.saved.clear();
                    self.search = None;
                }
                if signed_in && !was {
                    self.request(Request::LoadLibrary);
                    self.load_current();
                    if let Some(uri) = self.playback.uri() {
                        self.check_saved(uri.to_owned());
                    }
                }
            }
            Msg::Saved(uri, saved) => {
                if self.playback.uri() == Some(uri.as_str()) {
                    self.playback.saved = Some(saved);
                }
                self.list_liked(&uri, saved);
                self.saved_for_good(&uri, saved);
                self.saved.insert(uri, saved);
            }
            Msg::Me(me) => {
                self.me = Some(me);
                self.ask_members();
            }
            Msg::Library(l) => {
                let mut library = merge_library(self.library.as_ref(), l, &mut self.deleting);
                self.keep_changes(&mut library);
                self.library = Some(library);
                self.ask_members();
            }
            Msg::Members(playlist, uris) => self.members_arrived(playlist, uris),
            Msg::DeleteFailed(uri) => {
                self.deleting.remove(&uri);
            }
            Msg::Page(route, mut data) => {
                if matches!(route, Route::Liked) {
                    hide_unliked(&mut data, &mut self.unliked);
                }
                if !matches!(route, Route::Liked) && self.history.current() == &route && !self.saved.contains_key(&data.header.uri) {
                    self.check_saved(data.header.uri.clone());
                }
                self.pages.insert(route.clone(), data);
                self.mix_page_arrived(&route);
            }
            Msg::PageFailed(route, e) => {
                self.mix_page_failed(&route);
                self.page_errors.insert(route, e);
            }
            Msg::Home(h) => {
                self.home = Some(h);
                self.home_error = None;
            }
            Msg::HomeFailed(e) => self.home_error = Some(e),
            Msg::Profile(p) => {
                self.profile = Some(p);
                self.profile_error = None;
            }
            Msg::ProfileFailed(e) => self.profile_error = Some(e),
            Msg::Created { uri, name, added } => {
                if self.cancelled.remove(&name) {
                    self.deleting.insert(uri.clone());
                    self.request(Request::DeletePlaylist(uri));
                    return;
                }
                if let Some(c) = self
                    .library
                    .as_mut()
                    .and_then(|l| l.playlists.iter_mut().find(|c| c.uri.starts_with(PENDING_PLAYLIST) && c.name == name))
                {
                    c.uri = uri.clone();
                }
                if added.is_empty() {
                    self.go_to = Route::from_uri(&uri);
                }
                for t in added {
                    self.in_playlist.insert((uri.clone(), t));
                }
            }
            Msg::Devices(d) => {
                self.devices = d;
                self.devices_error = None;
            }
            Msg::DevicesFailed(e) => self.devices_error = Some(e),
            Msg::Remote(r) => self.apply_remote(r),
            Msg::Jam(jam) => self.jam_arrived(jam),
            Msg::JamFailed(e) => {
                self.jam_signing_in = false;
                match self.jam {
                    Some(_) => self.jam_error = Some(e),
                    None => self.show_notice(format!("Jam: {e}"), cx),
                }
            }
            Msg::JamSignIn => self.jam_signing_in = true,
            Msg::JamOffer(token, host) => self.jam_offered(token, host),
            Msg::Radio(track, playlist) => self.radio_arrived(track, playlist),
            Msg::Search(q, r) => self.search = Some((q, r)),
            Msg::Notice(text) => self.show_notice(text, cx),
            Msg::ListEnded(song) => self.list_ended(song, cx),
            Msg::FeedbackSent(answer) => self.feedback_sent(answer),
            Msg::MoreSongs(after, uris) => self.more_arrived(after, uris, cx),
            msg @ (Msg::UpdateChecked(_) | Msg::UpdateProgress(_) | Msg::UpdateInstalled(_)) => self.update_message(msg, cx),
            msg @ (Msg::Met(_) | Msg::InstallProgress(_) | Msg::PlayerInstalled(_) | Msg::KeySaved(_) | Msg::Forgotten(_)) => {
                match &msg {
                    Msg::KeySaved(Ok(())) => self.show_notice("Player key saved. The player starts again with it".into(), cx),
                    Msg::Forgotten(Ok(())) => self.show_notice(format!("Everything is deleted from this {}", if engine::mobile() { "phone" } else { "PC" }), cx),
                    Msg::Forgotten(Err(e)) => self.show_notice(format!("The player's data is still here. {e}"), cx),
                    _ => {}
                }
                self.setup_message(msg);
            }
        }
        cx.notify();
    }

    pub fn show_notice(&mut self, text: String, cx: &mut Context<Self>) {
        let shown = Duration::from_secs((text.len() as u64 / NOTICE_LETTERS_A_SECOND).max(5));
        self.notice = Some(text);
        self.notice_seq += 1;
        let seq = self.notice_seq;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(shown).await;
            let _ = this.update(cx, |m, cx| {
                if m.notice_seq == seq {
                    m.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(not(target_os = "android"))]
pub fn open_page(url: &str, cx: &mut gpui::App) {
    cx.open_url(url);
}

/// Gpui can't open the browser on Android.
#[cfg(target_os = "android")]
pub fn open_page(url: &str, _cx: &mut gpui::App) {
    if let Err(e) = crate::android::open_browser(url) {
        log::warn!("{e}");
    }
}

pub fn icon(name: &str, size: f32, color: Rgba) -> impl IntoElement {
    svg().path(format!("icons/{name}.svg")).size(px(size)).flex_none().text_color(color)
}

/// Spotify's sign belongs next to its songs, and leads to them there. Its rules: at least 21 px, and white or black on a colour.
pub fn spotify_sign(id: &'static str, uri: &str) -> gpui::Stateful<Div> {
    use gpui::prelude::*;
    use touch::Hot as _;
    let url = menu::web_link(uri);
    div()
        .id(id)
        .debug_selector(move || id.into())
        .size(px(32.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hot(theme::haze())
        .child(svg().path("brand/spotify.svg").size(px(22.)).text_color(theme::pure()))
        .tooltip(tip("Listen on Spotify"))
        .on_click(move |_, _, cx| open_page(&url, cx))
}

pub(super) const SPOTIFY: &str = "https://open.spotify.com";

/// The sign with the name, for the end of a page. Its rules: at least 70 px wide.
pub fn spotify_name(id: &'static str) -> gpui::Stateful<Div> {
    use gpui::prelude::*;
    let logo = svg().path("brand/spotify-name.svg").w(px(100.)).h(px(100. * 225.25 / 823.46)).flex_none().text_color(theme::pure());
    div().id(id).debug_selector(move || id.into()).cursor_pointer().child(logo).tooltip(tip("Open Spotify")).on_click(|_, _, cx| open_page(SPOTIFY, cx))
}

/// A cover, whole and square with small corners. A picture of a person is round.
pub fn art(image: Option<Arc<Image>>, size: Pixels, round: bool) -> AnyElement {
    use gpui::StyledImage;
    let radius = if round { size / 2. } else { px(theme::corner(zoom::unpx(size))) };
    let frame = div().size(size).flex_none().rounded(radius).bg(theme::raised());
    match image {
        // Without its own shape gpui gives it that of the picture, and a tall photo sticks out.
        Some(i) => frame.child(img(i).size_full().aspect_square().rounded(radius).object_fit(gpui::ObjectFit::Cover)).into_any_element(),
        None => frame.flex().items_center().justify_center().child(icon("music", zoom::unpx(size) * 0.4, theme::soft().opacity(0.5))).into_any_element(),
    }
}

pub fn label(text: impl Into<gpui::SharedString>, size: f32, weight: gpui::FontWeight, color: Rgba) -> Div {
    div().text_size(zoom::letters(size)).font_weight(weight).text_color(color).child(text.into())
}

pub struct Tip(gpui::SharedString);

impl gpui::Render for Tip {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        // A finger can't point at something without pressing it.
        if engine::mobile() {
            return div();
        }
        div().px(px(10.)).py(px(5.)).rounded(px(10.)).bg(theme::selected()).child(label(self.0.clone(), 12., gpui::FontWeight::SEMIBOLD, theme::text()))
    }
}

pub fn tip(text: impl Into<gpui::SharedString>) -> impl Fn(&mut gpui::Window, &mut gpui::App) -> gpui::AnyView + 'static {
    let text = text.into();
    move |_, cx| gpui::AppContext::new(cx, |_| Tip(text.clone())).into()
}

pub fn keycap(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .flex_none()
        .h(px(20.))
        .px(px(6.))
        .pb(px(2.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .bg(theme::line())
        .child(label(text.into(), 11., gpui::FontWeight::SEMIBOLD, theme::text_2()))
}

pub fn switch(id: impl Into<gpui::ElementId>, on: bool) -> gpui::Stateful<Div> {
    use gpui::{AnimationExt, SpringAnimation, SpringConfig, prelude::*};
    const GLIDE: SpringConfig = SpringConfig::new(700., 44., 1.);
    const REACH: f32 = 100.;
    let id = id.into();
    let track = div().size_full().relative().rounded_full().with_spring(
        (id.clone(), "glide"),
        SpringAnimation::new(GLIDE).to(gpui::px(if on { REACH } else { 0. })),
        |el, at| {
            let t = f32::from(at) / REACH;
            let knob = div().absolute().top(px(4.)).left(px(4. + 20. * t)).size(px(20.)).rounded_full().bg(theme::mix(theme::text(), theme::on_accent(), t));
            el.bg(theme::mix(theme::track(), theme::accent(), t)).child(knob)
        },
    );
    div().id(id).w(px(48.)).h(px(28.)).flex_none().cursor_pointer().child(track)
}

#[derive(Default)]
pub struct Popover {
    pub open: bool,
    closed_by_press: bool,
}

impl Popover {
    pub fn dismiss(&mut self) {
        if self.open {
            self.open = false;
            self.closed_by_press = true;
        }
    }

    pub fn press(&mut self) -> bool {
        if std::mem::take(&mut self.closed_by_press) {
            return false;
        }
        self.open = !self.open;
        self.open
    }

    pub fn frame(&mut self) {
        self.closed_by_press = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib(uris: &[&str]) -> Library {
        Library { playlists: uris.iter().map(|u| Card { uri: (*u).into(), ..Default::default() }).collect(), ..Default::default() }
    }

    fn uris(l: &Library) -> Vec<&str> {
        l.playlists.iter().map(|c| c.uri.as_str()).collect()
    }

    #[test]
    fn songs_already_in_an_unopened_playlist_are_known() {
        let (tx, rx) = async_channel::unbounded();
        let mut m = Model::new(tx);
        m.me = Some(Me { id: "me".into(), ..Default::default() });
        let card = |uri: &str, owner: &str, snap: &str| Card {
            uri: uri.into(),
            owner_id: Some(owner.into()),
            snapshot: Some(snap.into()),
            ..Default::default()
        };
        m.library = Some(Library { playlists: vec![card("p:mine", "me", "s1"), card("p:other", "x", "s1")], ..Default::default() });
        let asked = || -> Vec<Vec<(String, String)>> {
            std::iter::from_fn(|| rx.try_recv().ok())
                .filter_map(|r| match r {
                    Request::Members(v) => Some(v),
                    _ => None,
                })
                .collect()
        };
        m.ask_members();
        assert_eq!(asked(), [vec![("p:mine".to_owned(), "s1".to_owned())]]);
        m.ask_members();
        assert!(asked().is_empty());
        m.members_arrived("p:mine".into(), vec!["t:a".into()]);
        assert!(m.in_playlist("p:mine", "t:a"));
        assert!(!m.in_playlist("p:mine", "t:b"));
        m.toggle_in_playlist("p:mine", "Mine", "t:a");
        assert!(!m.in_playlist("p:mine", "t:a"));
    }

    fn songs_page(uris: &[&str], meta: &str, complete: bool) -> PageData {
        let mut page = PageData { complete, ..Default::default() };
        page.header.meta = meta.into();
        page.tracks = uris.iter().map(|u| Track { uri: (*u).into(), ..Default::default() }).collect();
        page
    }

    #[test]
    fn removing_and_putting_back_a_song_keeps_the_count_right() {
        let mut page = songs_page(&["a", "b", "c", "b"], "someone · 4 songs", true);
        assert!(page.remove_track("x").is_none());
        assert_eq!(page.header.meta, "someone · 4 songs");
        let (at, track) = page.remove_track("b").unwrap();
        assert_eq!((at, page.tracks.len(), page.header.meta.as_str()), (1, 2, "someone · 2 songs"));
        page.put_track(at, track);
        assert_eq!((page.tracks[1].uri.as_str(), page.header.meta.as_str()), ("b", "someone · 3 songs"));
        let mut liked = songs_page(&["a"], "3963 songs", false);
        liked.remove_track("a");
        assert_eq!(liked.header.meta, "3962 songs");
    }

    #[test]
    fn an_old_list_does_not_bring_back_an_unliked_song() {
        let mut unliked = HashMap::from([("b".to_owned(), (1, Track::default()))]);
        for (uris, meta, complete, left, hidden) in [
            (&["a"][..], "2 songs", false, "2 songs", 1),
            (&["a", "b"][..], "2 songs", true, "1 song", 1),
            (&["a"][..], "1 song", true, "1 song", 0),
        ] {
            let mut page = songs_page(uris, meta, complete);
            hide_unliked(&mut page, &mut unliked);
            assert_eq!((page.tracks.len(), page.header.meta.as_str(), unliked.len()), (1, left, hidden));
        }
    }

    #[test]
    fn reload_keeps_pending_rows_and_hides_deleting_ones() {
        let pending = format!("{PENDING_PLAYLIST}1");
        let old = lib(&[&pending, "spotify:playlist:a"]);
        let mut deleting = HashSet::from(["spotify:playlist:b".to_owned(), "spotify:playlist:gone".to_owned()]);
        let merged = merge_library(Some(&old), lib(&["spotify:playlist:a", "spotify:playlist:b"]), &mut deleting);
        assert_eq!(uris(&merged), [pending.as_str(), "spotify:playlist:a"]);
        assert_eq!(deleting, HashSet::from(["spotify:playlist:b".to_owned()]));
        let merged = merge_library(Some(&merged), lib(&["spotify:playlist:a"]), &mut deleting);
        assert!(deleting.is_empty());
        assert_eq!(uris(&merged), [pending.as_str(), "spotify:playlist:a"]);
        assert_eq!(uris(&merge_library(None, lib(&["spotify:playlist:a"]), &mut deleting)), ["spotify:playlist:a"]);
    }

    #[test]
    fn pending_rows_have_no_route() {
        assert!(Route::from_uri(&format!("{PENDING_PLAYLIST}3")).is_none());
    }

    #[test]
    fn popover_button_press_while_open_closes_it_once() {
        let mut p = Popover::default();
        assert!(p.press());
        p.dismiss();
        assert!(!p.press());
        assert!(!p.open);
        p.frame();
        assert!(p.press());
        p.dismiss();
        p.frame();
        assert!(p.press());
    }

    fn picture(n: usize) -> Vec<u8> {
        let shade = |v: usize| (v % 251) as u8;
        let pixels = image::RgbImage::from_fn(32, 32, |x, y| image::Rgb([shade(x as usize + n), shade(y as usize + n / 251), shade(n)]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        pixels.write_to(&mut bytes, image::ImageFormat::Jpeg).unwrap();
        bytes.into_inner()
    }

    #[gpui::test]
    fn idle_covers_are_released_and_shown_ones_stay(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext;
        const COUNT: usize = 420;
        let (tx, _rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        let cx = cx.add_empty_window();
        let start = Instant::now();
        let url = |n: usize| format!("cover-{n}");
        let images: Vec<Arc<Image>> = (0..COUNT).map(|n| Arc::new(Image::from_bytes(ImageFormat::Jpeg, picture(n)))).collect();
        model.update(cx, |m, _| {
            m.covers.new_frame();
            for (n, image) in images.iter().enumerate() {
                let at = start + Duration::from_millis(n as u64);
                m.covers.put(url(n), image.clone(), at);
                m.covers.get(&url(n), at);
            }
        });
        cx.update(|window, cx| {
            for image in &images {
                image.clone().get_render_image(window, cx);
            }
        });
        cx.run_until_parked();
        cx.update(|window, cx| assert!(images.iter().all(|i| i.clone().get_render_image(window, cx).is_some())));
        model.update(cx, |m, cx| {
            m.covers.new_frame();
            m.covers.get(&url(0), start);
            m.sweep_covers(start + Duration::from_secs(120), cx);
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert!(images[0].is_asset_cached(cx), "the cover on screen keeps its picture");
            assert!(images[1..].iter().all(|i| !i.is_asset_cached(cx)), "every idle cover is released");
        });
        model.update(cx, |m, _| {
            let held = (0..COUNT).filter(|&n| m.covers.get(&url(n), start).is_some()).count();
            assert_eq!(held, 400, "older bytes are dropped");
            assert!(m.covers.request(&url(1)), "a dropped cover can be asked for again");
        });
    }

    #[test]
    fn image_format_from_magic_bytes() {
        assert!(matches!(image_format(b"\x89PNG\r\n"), ImageFormat::Png));
        assert!(matches!(image_format(b"RIFF\0\0\0\0WEBPVP8"), ImageFormat::Webp));
        assert!(matches!(image_format(&[0xff, 0xd8, 0xff]), ImageFormat::Jpeg));
    }
}
