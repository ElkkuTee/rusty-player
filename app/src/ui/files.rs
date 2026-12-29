use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, PathPromptOptions, SharedString, Styled, Window, div, prelude::*};

use super::pages::{page, round_button};
use super::shell::Shell;
use super::zoom::px;
use super::{Model, icon, label, now_ms, popup, theme};
use engine::backend::Request;
use engine::files::{self, Song};
use engine::nav::Route;
use engine::player::{Command, Event, Status};
use engine::web_api::library::Track;

/// Spotify's player may still talk about its old song for a moment after a file took over.
const OLD_NEWS: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Shown {
    #[default]
    Songs,
    Albums,
    Artists,
}

/// The person's own music: the list, and since when it is what plays.
#[derive(Default)]
pub struct Files {
    pub list: Vec<Song>,
    pub(super) adding: bool,
    since: Option<Instant>,
}

impl Files {
    fn route() -> Route {
        Route::Files(files::ALL.into())
    }
}

impl Model {
    pub fn plays_files(&self) -> bool {
        self.files.since.is_some()
    }

    pub(super) fn files_arrived(&mut self, list: Vec<Song>) {
        self.files.list = list;
        self.space = Default::default();
        let open: Vec<Route> = self.pages.keys().filter(|r| matches!(r, Route::Files(_))).cloned().collect();
        open.iter().for_each(|r| self.show_files(r));
    }

    pub(super) fn show_files(&mut self, route: &Route) {
        if let Route::Files(page) = route {
            self.pages.insert(route.clone(), files::page(&self.files.list, page));
        }
    }

    pub(super) fn files_added(&mut self, new: usize, unreadable: usize, cx: &mut Context<Self>) {
        self.files.adding = false;
        let text = match (new, unreadable) {
            (0, 0) => "These songs are already in Your files".into(),
            (0, _) => "No music that can be played was found. Use MP3, FLAC, M4A, OGG or WAV files".into(),
            (n, 0) => format!("{} added", files::count(n)),
            (n, bad) => format!("{} added, {bad} could not be read", files::count(n)),
        };
        self.show_notice(text, cx);
    }

    /// Every way to start music ends up here first. True when the song is a file and plays from this app.
    pub(super) fn play_file(&mut self, context: Option<&str>, uris: &[String], track: &str) -> bool {
        if !context.is_some_and(files::is_file) && !files::is_file(track) {
            self.leave_files();
            return false;
        }
        let page = files::page(&self.files.list, context.unwrap_or(files::ALL));
        let list = (uris.len() < 2).then(|| context.unwrap_or(files::ALL).to_owned());
        let tracks: Vec<Track> = if uris.len() > 1 { files::page(&files::pick(&self.files.list, uris), files::ALL).tracks } else { page.tracks };
        let (order, first) = self.mix_files(list, &tracks, track);
        let songs = files::pick(&self.files.list, &order);
        if songs.is_empty() {
            return true;
        }
        if !self.plays_files() {
            if self.playback.playing() {
                self.send([Command::Pause]);
            }
            self.files.since = Some(Instant::now());
            self.remote = None;
            self.playback.context = None;
            self.request(Request::Files(Command::SetVolume { volume: self.playback.volume }));
        }
        self.request(Request::PlayFiles { songs, first });
        true
    }

    /// Spotify takes over again.
    pub(super) fn leave_files(&mut self) {
        if self.files.since.take().is_some() {
            self.request(Request::Files(Command::Pause));
            self.playback.status = Status::Paused;
            self.playback.upcoming.clear();
            self.mixing.mix = None;
        }
    }

    pub(super) fn file_event(&mut self, event: Event, cx: &mut Context<Self>) {
        if let Event::Error { message } = event {
            self.show_notice(message, cx);
            return;
        }
        if !self.plays_files() {
            return;
        }
        let (logged_in, is_active) = (self.playback.logged_in, self.playback.is_active);
        let changed = self.playback.apply(event);
        (self.playback.logged_in, self.playback.is_active) = (logged_in, is_active);
        self.mix_moved();
        if changed {
            self.tell(popup::Say::Song);
        }
    }

    /// What Spotify's player says while a file plays. Only news about who is signed in counts, until it starts to play itself.
    pub(super) fn spotify_event(&mut self, event: Event) -> Option<Event> {
        let Some(since) = self.files.since else { return Some(event) };
        let starts = matches!(&event, Event::PlaybackChanged { status: Status::Playing }) || matches!(&event, Event::PlaybackState(s) if s.status == Status::Playing && s.is_active);
        match event {
            _ if starts && since.elapsed() > OLD_NEWS => {
                self.leave_files();
                self.request(Request::Player(Command::GetState));
                Some(event)
            }
            Event::AuthState { .. } | Event::DeviceChanged { .. } => Some(event),
            Event::PlaybackState(s) => {
                (self.playback.logged_in, self.playback.is_active) = (Some(true), s.is_active);
                None
            }
            _ => None,
        }
    }

    pub(super) fn remove_files(&mut self, uris: Vec<String>) {
        self.files.list.retain(|s| !uris.contains(&s.uri));
        self.files_arrived(self.files.list.clone());
        self.request(Request::RemoveFiles(uris));
    }

    pub(super) fn found_files(&self, q: &str) -> Vec<Track> {
        const MOST: usize = 8;
        let tracks: Vec<Track> = self.files.list.iter().map(Song::track).collect();
        super::tracks::view(&tracks, Default::default(), q).into_iter().take(MOST).map(|i| tracks[i].clone()).collect()
    }

    pub(super) fn resume_file(&mut self) -> bool {
        let Some(uri) = self.playback.uri().filter(|u| files::is_file(u)).map(str::to_owned) else { return false };
        if self.plays_files() {
            return false;
        }
        let at = self.playback.position_at(now_ms());
        self.play_file(None, &[], &uri);
        self.request(Request::Files(Command::Seek { position_ms: at as u64 }));
        true
    }
}

/// The sign of Your files, in the place where a list has its cover.
pub(super) fn tile(size: f32) -> AnyElement {
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(theme::corner(size)))
        .bg(theme::raised())
        .flex()
        .items_center()
        .justify_center()
        .child(icon("music", size * 0.42, theme::text()))
        .into_any_element()
}

impl Shell {
    pub(super) fn add_files(&mut self, folder: bool, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions { files: !folder, directories: folder, multiple: true, prompt: Some("Add music".into()) });
        let model = self.model.clone();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = asked.await else { return };
            model.update(cx, |m, cx| {
                m.take_files(paths);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn files_actions(&self, narrow: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (adding, empty) = {
            let files = &self.model.read(cx).files;
            (files.adding, files.list.is_empty())
        };
        let add = if (narrow || super::room::phone()) && !empty {
            round_button("files-add", "plus", if adding { theme::text_3() } else { theme::text() }).tooltip(super::tip("Add music"))
        } else {
            let text = if adding { "Adding…" } else { "Add music" };
            let add = if empty { super::setup::button("files-add", text, true) } else { super::setup::quiet_button("files-add", text) };
            add.min_h(px(44.)).rounded(px(22.)).self_center()
        };
        let add = add.debug_selector(|| "files-add".into()).on_click(cx.listener(|this, _, _, cx| this.add_files(false, cx)));
        let folder = (!engine::mobile() && !narrow).then(|| {
            round_button("files-folder", "folder", theme::text()).tooltip(super::tip("Add a folder")).on_click(cx.listener(|this, _, _, cx| this.add_files(true, cx))).into_any_element()
        });
        [add.into_any_element()].into_iter().chain(folder).collect()
    }

    pub(super) fn files_pills(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        const ALL: [(Shown, &str); 3] = [(Shown::Songs, "Songs"), (Shown::Albums, "Albums"), (Shown::Artists, "Artists")];
        let current = ALL.iter().position(|(s, _)| *s == self.files_shown).unwrap_or(0);
        let items = ALL
            .into_iter()
            .map(|(shown, name)| {
                let pick: super::pills::OnPick = Box::new(cx.listener(move |this, _, _, cx| {
                    this.files_shown = shown;
                    cx.notify();
                }));
                (SharedString::from(name), pick)
            })
            .collect();
        super::pills::pills("files-shown", items, current, 6., true, None, window).into_any_element()
    }

    /// Your files as albums or artists, or the way in when there are none yet.
    pub(super) fn files_page(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let empty = self.model.read(cx).files.list.is_empty();
        if self.files_shown == Shown::Songs && !empty {
            return None;
        }
        let title = label("Your files", if super::room::phone() { 30. } else { 40. }, FontWeight::BOLD, theme::text()).line_height(gpui::relative(1.1));
        let narrow = self.main_w < super::pages::NARROW;
        let actions = self.files_actions(narrow, cx);
        if empty {
            let words = "Play your own music here. It works without internet and without Spotify.";
            let body = page()
                .child(title)
                .child(label(words, 15., FontWeight::NORMAL, theme::text_2()))
                .child(div().pt(px(4.)).flex().gap(px(10.)).children(actions));
            return Some(body.into_any_element());
        }
        let list = &self.model.read(cx).files.list;
        let (prefix, cards) = if self.files_shown == Shown::Albums { ("files-album", files::albums(list)) } else { ("files-artist", files::artists(list)) };
        let room = self.main_w - 2. * super::room::page_x();
        let head = div().flex().flex_wrap().items_center().justify_between().gap(px(12.)).child(title).child(div().flex().gap(px(10.)).children(actions));
        let pills = self.files_pills(window, cx);
        let grid = self.card_grid(prefix, cards, room, cx);
        Some(page().child(head).child(pills).child(grid).into_any_element())
    }

    pub(super) fn open_files(&mut self, cx: &mut Context<Self>) {
        self.go(Files::route(), cx);
    }
}

impl Model {
    fn take_files(&mut self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.files.adding = true;
            self.request(Request::AddFiles(paths));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::backend::Msg;
    use engine::player::{PlaybackState, soloist::Update};

    fn song(name: &str) -> Song {
        Song { uri: format!("file:{name}"), name: name.into(), album: "Blue".into(), duration_ms: 60_000, ..Default::default() }
    }

    fn state(uri: &str, status: Status) -> Event {
        let item = engine::player::Entity { uri: uri.into(), ..Default::default() };
        Event::PlaybackState(PlaybackState { status, item: Some(item), is_active: true, ..Default::default() })
    }

    fn model(cx: &mut gpui::TestAppContext) -> (gpui::Entity<Model>, async_channel::Receiver<Request>) {
        let (tx, rx) = async_channel::unbounded();
        let model = cx.new(|_| Model::new(tx));
        model.update(cx, |m, cx| m.handle(Msg::Files(["a", "b"].map(song).to_vec()), cx));
        while rx.try_recv().is_ok() {}
        (model, rx)
    }

    #[gpui::test]
    fn a_file_plays_here_and_pauses_spotify(cx: &mut gpui::TestAppContext) {
        let (model, rx) = model(cx);
        model.update(cx, |m, cx| {
            m.handle(Msg::Player(Update::Event(state("spotify:track:x", Status::Playing))), cx);
            while rx.try_recv().is_ok() {}
            m.play_in(Some("file:all".into()), Vec::new(), "file:b".into());
            let asked: Vec<Request> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
            assert!(matches!(asked[0], Request::Player(Command::Pause)));
            assert!(matches!(asked.last(), Some(Request::PlayFiles { songs, first }) if songs.len() == 2 && first == "file:b"));
            m.handle(Msg::File(state("file:b", Status::Playing)), cx);
            m.handle(Msg::Player(Update::Event(state("spotify:track:x", Status::Paused))), cx);
            assert_eq!(m.playback.uri(), Some("file:b"), "old news from Spotify's player changes nothing");
            m.skip_next();
            assert!(matches!(rx.try_recv(), Ok(Request::Files(Command::SkipNext))));
            m.toggle_play();
            assert!(matches!(rx.try_recv(), Ok(Request::Files(Command::Pause))));
        });
    }

    #[gpui::test]
    fn a_spotify_song_takes_over_from_a_file(cx: &mut gpui::TestAppContext) {
        let (model, rx) = model(cx);
        model.update(cx, |m, cx| {
            m.play_in(None, Vec::new(), "file:a".into());
            m.handle(Msg::File(state("file:a", Status::Playing)), cx);
            while rx.try_recv().is_ok() {}
            m.play_in(Some("spotify:album:y".into()), Vec::new(), "spotify:track:y".into());
            assert!(matches!(rx.try_recv(), Ok(Request::Files(Command::Pause))));
            assert!(!m.plays_files());
            m.handle(Msg::File(state("file:a", Status::Paused)), cx);
            m.handle(Msg::Player(Update::Event(state("spotify:track:y", Status::Playing))), cx);
            assert_eq!(m.playback.uri(), Some("spotify:track:y"));
        });
    }

    #[gpui::test]
    fn removed_files_leave_every_page_at_once(cx: &mut gpui::TestAppContext) {
        let (model, _rx) = model(cx);
        model.update(cx, |m, _| {
            let album = Route::Files("file:album:Blue".into());
            m.navigate(album.clone());
            assert_eq!(m.pages[&album].tracks.len(), 2);
            m.remove_files(vec!["file:a".into()]);
            assert_eq!(m.pages[&album].tracks.len(), 1);
            assert_eq!(m.found_files("B").len(), 1);
        });
    }
}
