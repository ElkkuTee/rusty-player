use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::files::player::Order;
use crate::jam::auth::Plan;
use crate::nav::{Route, id_of};
use crate::player::soloist::{self, Control, Update};
use crate::player::{Command, Entity};
use crate::{cache, jam, setup};
use crate::web_api::WebApi;
use crate::web_api::player::{Device, Remote};
use crate::web_api::library::{Emptiness, Home, Library, Me, PageData, PlaylistChanges, Profile, SearchResults, Track};

pub const NOT_ON_THE_LIST: &str = "Use the Spotify account that made the app, or add this one under User Management in the dashboard.";
const PUT_BACK_AFTER: [std::time::Duration; 3] = [std::time::Duration::ZERO, std::time::Duration::from_secs(1), std::time::Duration::from_secs(4)];
const REMOTE_POLL_SECS: u64 = 3;
const IDLE_POLL_SECS: u64 = 30;
const BACKGROUND_POLL_SECS: u64 = 60;

#[derive(Clone)]
pub enum Request {
    Player(Command),
    RestartPlayer,
    Cover(String),
    Lyrics(crate::lyrics::Song),
    /// The first step of the tutorial: who are you, and do you have Premium?
    Meet,
    /// The person says themselves whether they have Premium, because Spotify did not.
    HasPremium(bool),
    SignIn,
    PairPlayer,
    /// Signs in once more in the browser, for a player that can't use the saved sign-in or has another account.
    PlayerSignIn,
    SignOut,
    CheckSaved(String),
    SetSaved(String, bool),
    Unlike(Vec<String>),
    LoadLibrary,
    LoadPage(Route),
    LoadHome,
    Search(String),
    /// More songs by this artist, to go on after that song.
    MoreBy(Entity, String),
    /// Songs of this genre by these artists, for Drift.
    DriftSongs { genre: usize, artists: Vec<String> },
    /// Lets Spotify's DJ go on to its next genre.
    SwitchGenre,
    PlayIn(crate::start::Order),
    LookRemote,
    Remote(Command),
    LoadDevices,
    Transfer(String),
    AddToPlaylist { playlist: String, name: String, uris: Vec<String> },
    RemoveFromPlaylist { playlist: String, uris: Vec<String>, back: Vec<(usize, String)> },
    Members(Vec<(String, String)>),
    CreatePlaylist { name: String, uris: Vec<String> },
    UpdatePlaylist(String, PlaylistChanges),
    DeletePlaylist(String),
    AddFiles(Vec<std::path::PathBuf>),
    RemoveFiles(Vec<String>),
    /// Looks for music on the phone. The first time it also finds songs that were taken off the list, and tells how many there are.
    FindFiles { first: bool },
    MeasureStorage,
    ClearSaved,
    PlayFiles { songs: Vec<crate::files::Song>, first: String },
    OrderFiles(Vec<crate::files::Song>),
    Files(Command),
    Shutdown,
    Focus(bool),
    Jam(jam::worker::Action),
    LoadProfile,
    InstallPlayer,
    SaveKey(String),
    ClientIdChanged,
    ForgetEverything,
    CheckUpdate,
    GetUpdate(crate::update::Found),
    Feedback(String),
}

/// How the player on Android is doing.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub enum OnPhone {
    #[default]
    Off,
    Starting,
    Ready,
    Failed(&'static str),
}

pub enum Msg {
    PlayerSignInFailed,
    Player(Update),
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    OnPhone(OnPhone),
    File(crate::player::Event),
    Files(Vec<crate::files::Song>),
    FilesAdded { new: usize, unreadable: usize },
    FilesFound(usize),
    Storage(crate::system::Storage),
    Cover(String, Vec<u8>),
    Lyrics(String, crate::lyrics::Found),
    Auth { signed_in: bool, error: Option<String> },
    Saved(String, bool),
    Me(Me),
    Library(Library),
    Page(Route, PageData),
    PageFailed(Route, String),
    Home(Home),
    HomeFailed(String),
    Search(String, SearchResults),
    Notice(String),
    /// More songs for a genre of Drift. The last part says so.
    DriftSongs { genre: usize, songs: Vec<Track>, last: bool },
    GenreSwitched(bool),
    Started(u64),
    NotStarted(u64, Option<String>),
    /// The player on Android played this song and has nothing after it.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    ListEnded(Entity),
    /// What can play after that song.
    MoreSongs(String, Vec<String>),
    Created { uri: String, name: String, added: Vec<String> },
    DeleteFailed(String),
    Devices(Vec<Device>),
    DevicesFailed(String),
    Remote(Option<Remote>),
    Jam(Option<jam::api::Jam>),
    JamFailed(String),
    JamSignIn,
    Met(Result<jam::auth::Plan, String>),
    JamOffer(String, Option<String>),
    Radio(String, Option<String>),
    Members(String, Vec<String>),
    Profile(Profile),
    ProfileFailed(String),
    InstallProgress(f32),
    PlayerInstalled(Result<(), String>),
    KeySaved(Result<(), String>),
    Forgotten(Result<(), String>),
    UpdateChecked(Result<Option<crate::update::Found>, String>),
    UpdateProgress(f32),
    UpdateInstalled(Result<(), String>),
    FeedbackSent(Result<(), crate::feedback::Refused>),
}

pub struct Backend {
    pub requests: async_channel::Sender<Request>,
    pub messages: async_channel::Receiver<Msg>,
    pub stopped: async_channel::Receiver<()>,
}

pub fn start() -> Backend {
    let (req_tx, req_rx) = async_channel::unbounded();
    let (msg_tx, msg_rx) = async_channel::unbounded();
    let (stop_tx, stop_rx) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("backend".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(serve(req_rx, msg_tx));
            let _ = stop_tx.send_blocking(());
        })
        .expect("backend thread");
    Backend { requests: req_tx, messages: msg_rx, stopped: stop_rx }
}

async fn find_lyrics(http: &reqwest::Client, song: &crate::lyrics::Song) -> crate::lyrics::Found {
    use crate::lyrics::{Found, Line, fetch};
    let key = crate::cache::lyrics_key(&song.uri);
    if let Some(kept) = crate::cache::load::<Vec<Line>>(&key, crate::cache::SONG_AGE) {
        return Found::Lines(kept.data.into());
    }
    if crate::web_api::offline() {
        return Found::Failed;
    }
    match fetch(http, song).await {
        Ok(Some(lines)) => {
            crate::cache::save(&key, &lines);
            Found::Lines(lines.into())
        }
        Ok(None) => Found::Missing,
        Err(_) => Found::Failed,
    }
}

async fn watch_for_updates(http: reqwest::Client, out: async_channel::Sender<Msg>) {
    if let Ok(exe) = crate::update::place() {
        crate::update::clean_up(&exe);
    }
    loop {
        if let Ok(Some(found)) = crate::update::check(&http).await {
            let _ = out.send(Msg::UpdateChecked(Ok(Some(found)))).await;
        }
        tokio::time::sleep(crate::update::EVERY).await;
    }
}

async fn serve(requests: async_channel::Receiver<Request>, out: async_channel::Sender<Msg>) {
    let http = crate::http::client();
    let (ctl_tx, ctl_rx) = async_channel::unbounded();
    let (upd_tx, upd_rx) = async_channel::unbounded();
    let player = tokio::spawn(soloist::run(http.clone(), ctl_rx, upd_tx));
    let fwd = out.clone();
    tokio::spawn(async move {
        while let Ok(u) = upd_rx.recv().await {
            let _ = fwd.send(Msg::Player(u)).await;
        }
    });

    let unsure = std::sync::Arc::new(std::sync::Mutex::new(None));
    let shelf = crate::files::Shelf::open();
    let _ = out.send(Msg::Files(shelf.songs())).await;
    let (file_tx, file_rx) = async_channel::unbounded();
    let deck = crate::files::player::spawn(shelf.clone(), 100, file_tx);
    let fwd = out.clone();
    tokio::spawn(async move {
        while let Ok(event) = file_rx.recv().await {
            let _ = fwd.send(Msg::File(event)).await;
        }
    });

    let api = WebApi::new(http.clone());
    let _ = out.send(Msg::Auth { signed_in: !api.signed_out().await, error: None }).await;
    let (focus_tx, focus_rx) = tokio::sync::watch::channel(true);
    tokio::spawn(poll_remote(api.clone(), out.clone(), focus_rx));
    #[cfg(target_os = "android")]
    crate::web_player::listen(api.clone(), http.clone(), out.clone());
    get_player_ready(&api);
    let (play_tx, play_rx) = async_channel::unbounded();
    let door = crate::start::Spotify { api: api.clone(), player: ctl_tx.clone() };
    tokio::spawn(crate::start::run(door, play_rx, ctl_tx.clone(), out.clone()));
    let (jam_tx, jam_rx) = async_channel::unbounded();
    tokio::spawn(jam::worker::run(jam_rx, out.clone(), ctl_tx.clone()));

    if !crate::web_api::offline() && !cfg!(debug_assertions) {
        tokio::spawn(watch_for_updates(http.clone(), out.clone()));
    }

    while let Ok(req) = requests.recv().await {
        match req {
            Request::CheckUpdate => {
                let (http, out) = (http.clone(), out.clone());
                tokio::spawn(async move {
                    let _ = out.send(Msg::UpdateChecked(crate::update::check(&http).await.map_err(|e| e.to_string()))).await;
                });
            }
            Request::Feedback(text) => {
                let (http, out) = (http.clone(), out.clone());
                tokio::spawn(async move {
                    let _ = out.send(Msg::FeedbackSent(crate::feedback::send(&http, &text).await)).await;
                });
            }
            Request::GetUpdate(found) => {
                let (http, out) = (http.clone(), out.clone());
                tokio::spawn(async move {
                    let progress = |p| {
                        let _ = out.try_send(Msg::UpdateProgress(p));
                    };
                    let res = match crate::update::place() {
                        Ok(exe) => crate::update::install(&http, &found, &exe, progress).await.map_err(|e| e.to_string()),
                        Err(e) => Err(e.to_string()),
                    };
                    let _ = out.send(Msg::UpdateInstalled(res)).await;
                });
            }
            Request::Player(cmd) => {
                let _ = ctl_tx.send(Control::Send(cmd)).await;
            }
            Request::RestartPlayer => {
                let _ = ctl_tx.send(Control::Restart).await;
            }
            Request::AddFiles(paths) => {
                let (shelf, out) = (shelf.clone(), out.clone());
                tokio::task::spawn_blocking(move || {
                    let added = shelf.add(&paths);
                    let _ = out.send_blocking(Msg::Files(shelf.songs()));
                    let _ = out.send_blocking(Msg::FilesAdded { new: added.new, unreadable: added.unreadable });
                });
            }
            Request::RemoveFiles(uris) => {
                let _ = deck.send(Order::Forget(uris.clone()));
                let shelf = shelf.clone();
                tokio::task::spawn_blocking(move || shelf.remove(&uris));
            }
            Request::FindFiles { first } => {
                let (shelf, out) = (shelf.clone(), out.clone());
                tokio::task::spawn_blocking(move || {
                    #[cfg(target_os = "android")]
                    let there = crate::phone::music_on_phone();
                    #[cfg(not(target_os = "android"))]
                    let there: Option<Vec<std::path::PathBuf>> = None;
                    if first {
                        shelf.show_hidden();
                    }
                    let new = shelf.find(&there.unwrap_or_default(), |songs| drop(out.send_blocking(Msg::Files(songs))));
                    if new.is_some() {
                        let _ = out.send_blocking(Msg::Files(shelf.songs()));
                    }
                    if first {
                        let _ = out.send_blocking(Msg::FilesFound(new.unwrap_or(0)));
                    }
                });
            }
            req @ (Request::MeasureStorage | Request::ClearSaved) => {
                let out = out.clone();
                tokio::task::spawn_blocking(move || {
                    if matches!(req, Request::ClearSaved) {
                        crate::system::clear_saved();
                    }
                    let _ = out.send_blocking(Msg::Storage(crate::system::storage()));
                });
            }
            Request::PlayFiles { songs, first } => {
                let _ = deck.send(Order::Play { songs, first });
            }
            Request::OrderFiles(songs) => {
                let _ = deck.send(Order::Reorder(songs));
            }
            Request::Files(command) => {
                let _ = deck.send(Order::Do(command));
            }
            Request::Cover(url) if crate::files::is_file(&url) => {
                let (shelf, out) = (shelf.clone(), out.clone());
                tokio::task::spawn_blocking(move || {
                    if let Some(bytes) = shelf.cover(&url) {
                        let _ = out.send_blocking(Msg::Cover(url, bytes));
                    }
                });
            }
            Request::Cover(url) => {
                let http = http.clone();
                let out = out.clone();
                tokio::spawn(async move {
                    if let Ok(res) = http.get(&url).send().await
                        && res.status().is_success()
                        && let Ok(bytes) = res.bytes().await
                    {
                        let _ = out.send(Msg::Cover(url, bytes.to_vec())).await;
                    }
                });
            }
            Request::Lyrics(song) => {
                let (http, out) = (http.clone(), out.clone());
                tokio::spawn(async move {
                    let found = find_lyrics(&http, &song).await;
                    let _ = out.send(Msg::Lyrics(song.uri, found)).await;
                });
            }
            Request::Shutdown => break,
            Request::Focus(active) => {
                let _ = focus_tx.send(active);
                if active {
                    get_player_ready(&api);
                }
            }
            Request::PlayIn(order) => {
                let _ = play_tx.send(order).await;
            }
            Request::InstallPlayer => {
                let (http, out, ctl) = (http.clone(), out.clone(), ctl_tx.clone());
                tokio::spawn(async move {
                    let progress = |p| {
                        let _ = out.try_send(Msg::InstallProgress(p));
                    };
                    let res = setup::install_player(&http, progress).await.map_err(|e| e.to_string());
                    if res.is_ok() {
                        let _ = ctl.send(Control::Restart).await;
                    }
                    let _ = out.send(Msg::PlayerInstalled(res)).await;
                });
            }
            Request::SaveKey(key) => {
                let (out, ctl) = (out.clone(), ctl_tx.clone());
                tokio::spawn(async move {
                    let res = soloist::while_stopped(&ctl, setup::save_key(&key)).await;
                    let _ = out.send(Msg::KeySaved(res.map_err(|e| e.to_string()))).await;
                });
            }
            Request::ForgetEverything => {
                let _ = jam_tx.send(jam::worker::Action::Forget).await;
                let (api, out, ctl) = (api.clone(), out.clone(), ctl_tx.clone());
                let _ = deck.send(Order::Forget(shelf.songs().into_iter().map(|s| s.uri).collect()));
                shelf.clear();
                crate::mix::forget();
                let _ = out.send(Msg::Files(Vec::new())).await;
                tokio::spawn(async move {
                    #[cfg(target_os = "android")]
                    crate::web_player::stop();
                    api.sign_out().await;
                    let res = soloist::while_stopped(&ctl, setup::forget_everything()).await;
                    let _ = out.send(Msg::Forgotten(res.map_err(|e| e.to_string()))).await;
                });
            }
            Request::Jam(action) => {
                let _ = jam_tx.send(action).await;
            }
            #[cfg(target_os = "android")]
            Request::PairPlayer => {
                crate::web_player::stop();
                crate::web_player::start();
            }
            #[cfg(not(target_os = "android"))]
            Request::PairPlayer => {
                let _ = ctl_tx.send(Control::SignIn).await;
            }
            Request::Meet => {
                let (http, out, unsure) = (http.clone(), out.clone(), unsure.clone());
                tokio::spawn(async move {
                    let _awake = crate::web_api::auth::stay_awake();
                    let met = meet(&http, &unsure).await;
                    if !met.as_ref().is_err_and(|e| e == crate::web_api::auth::SIGN_IN_RESTARTED) {
                        let _ = out.send(Msg::Met(met)).await;
                    }
                });
            }
            Request::HasPremium(yes) => {
                let visitor = unsure.lock().unwrap().take();
                let out = out.clone();
                tokio::spawn(async move {
                    let met = match visitor {
                        _ if !yes => Ok(Plan::Free),
                        Some(visitor) => jam::auth::keep(visitor).await.map(|_| Plan::Premium).map_err(|e| e.to_string()),
                        None => Err("Sign in again".into()),
                    };
                    let _ = out.send(Msg::Met(met)).await;
                });
            }
            Request::PlayerSignIn => {
                let _ = jam_tx.send(jam::worker::Action::Forget).await;
                jam::auth::forget();
                let (api, http, out, ctl) = (api.clone(), http.clone(), out.clone(), ctl_tx.clone());
                tokio::spawn(async move {
                    let _awake = crate::web_api::auth::stay_awake();
                    if sign_in(&api, &http, &out).await {
                        let _ = ctl.send(Control::SignIn).await;
                    } else {
                        let _ = out.send(Msg::PlayerSignInFailed).await;
                    }
                });
            }
            Request::SignIn => {
                let (api, http, out, ctl) = (api.clone(), http.clone(), out.clone(), ctl_tx.clone());
                tokio::spawn(async move {
                    let _awake = crate::web_api::auth::stay_awake();
                    if sign_in(&api, &http, &out).await {
                        let _ = ctl.send(Control::SignIn).await;
                    }
                });
            }
            web_req => {
                if matches!(web_req, Request::SignOut) {
                    let _ = jam_tx.send(jam::worker::Action::Forget).await;
                }
                tokio::spawn(web(api.clone(), web_req, out.clone()));
            }
        }
    }
    let _ = ctl_tx.send(Control::Shutdown).await;
    let _ = player.await;
}

async fn put_back(api: &WebApi, playlist: &str, uri: &str, at: usize) -> bool {
    for wait in PUT_BACK_AFTER {
        tokio::time::sleep(wait).await;
        if api.put_in_playlist(playlist, uri, at).await.is_ok() {
            return true;
        }
    }
    false
}

fn changes_the_song(cmd: &crate::player::Command) -> bool {
    use crate::player::Command;
    matches!(cmd, Command::SkipNext | Command::SkipPrev | Command::Play { .. })
}

/// Songs that were found today are not asked for again. The rest arrives artist by artist, so the music can start early.
async fn drift_songs(api: &WebApi, out: &async_channel::Sender<Msg>, genre: usize, artists: Vec<String>) {
    use crate::drift::Found;
    let key = Found::key(genre);
    let mut found = cache::load::<Found>(&key, cache::DRIFT_AGE).filter(|c| c.fresh).map(|c| c.data).unwrap_or_default();
    let had = found.asked();
    if !had.is_empty() {
        let _ = out.send(Msg::DriftSongs { genre, songs: found.songs(), last: false }).await;
    }
    for artist in artists.into_iter().filter(|a| !had.contains(a)) {
        match api.songs_by(&artist).await {
            Ok(songs) => {
                let _ = out.send(Msg::DriftSongs { genre, songs: songs.clone(), last: false }).await;
                found.artists.push((artist, songs));
            }
            Err(e) => {
                eprintln!("drift: {e}");
                break;
            }
        }
    }
    cache::save(&key, &found);
    let _ = out.send(Msg::DriftSongs { genre, songs: Vec::new(), last: true }).await;
}

/// Spotify needs a moment before it tells what plays now.
async fn look_soon(api: &WebApi, out: &async_channel::Sender<Msg>) {
    // On a phone Spotify may have just started, and then it takes longer.
    let looks: &[u64] = if crate::MOBILE { &[600, 900, 1500, 2500] } else { &[600] };
    for wait in looks {
        tokio::time::sleep(std::time::Duration::from_millis(*wait)).await;
        if let Ok(r) = api.remote_state().await {
            let plays = r.as_ref().is_some_and(|r| r.status == crate::player::Status::Playing);
            let _ = out.send(Msg::Remote(r)).await;
            if plays {
                break;
            }
        }
    }
}

/// Connects the player on a phone ahead of the first song, so that one does not have to wait.
fn get_player_ready(api: &WebApi) {
    if !crate::MOBILE {
        return;
    }
    let api = api.clone();
    tokio::spawn(async move {
        if !api.signed_out().await {
            #[cfg(target_os = "android")]
            crate::web_player::start();
        }
    });
}

/// Goes on with the last song, also when the player has to connect first.
async fn play_on_this_phone(api: &WebApi) -> anyhow::Result<()> {
    #[cfg(target_os = "android")]
    crate::web_player::start();
    let mut last = crate::web_api::NotListed.into();
    for wait in crate::start::PHONE_WAITS {
        tokio::time::sleep(wait).await;
        match api.wake_here().await {
            Ok(()) => return Ok(()),
            Err(e) => last = e,
        }
    }
    Err(last)
}

async fn web(api: WebApi, req: Request, out: async_channel::Sender<Msg>) {
    let was_signed_in = !api.signed_out().await;
    match req {
        Request::Remote(cmd) => {
            #[cfg(target_os = "android")]
            if crate::web_player::does(&cmd) {
                return;
            }
            let mut done = api.remote_command(&cmd).await;
            if crate::MOBILE && done.is_err() && cmd == (crate::player::Command::Play { uri: None }) {
                done = play_on_this_phone(&api).await;
            }
            match done {
                Ok(()) if changes_the_song(&cmd) => look_soon(&api, &out).await,
                Ok(()) => {}
                #[cfg(target_os = "android")]
                Err(e) if e.is::<crate::web_api::NotListed>() => drop(out.send(Msg::Notice(format!("The song did not start. {}", crate::web_player::trouble()))).await),
                Err(e) => drop(out.send(Msg::Notice(format!("{} did not respond: {e}", if crate::MOBILE { "Spotify" } else { "The other device" }))).await),
            }
        }
        Request::LoadDevices => {
            let msg = match api.devices().await {
                Ok(d) => Msg::Devices(d),
                Err(e) => Msg::DevicesFailed(e.to_string()),
            };
            let _ = out.send(msg).await;
        }
        Request::Transfer(id) => {
            if let Err(e) = api.transfer(&id).await {
                let _ = out.send(Msg::Notice(format!("Could not move playback: {e}"))).await;
            }
            if let Ok(r) = api.remote_state().await {
                let _ = out.send(Msg::Remote(r)).await;
            }
        }
        Request::LookRemote if crate::MOBILE => look_soon(&api, &out).await,
        Request::LookRemote => {
            if let Ok(r) = api.remote_state().await {
                let _ = out.send(Msg::Remote(r)).await;
            }
        }
        Request::SignOut => {
            #[cfg(target_os = "android")]
            crate::web_player::stop();
            api.sign_out().await;
            crate::jam::auth::forget();
            cache::clear();
            let _ = out.send(Msg::Auth { signed_in: false, error: None }).await;
            return;
        }
        Request::ClientIdChanged => {
            #[cfg(target_os = "android")]
            crate::web_player::stop();
            api.sign_out().await;
            cache::clear();
            let _ = out.send(Msg::Auth { signed_in: false, error: None }).await;
            return;
        }
        Request::CheckSaved(uri) => {
            if let Ok(saved) = api.is_saved(&uri).await {
                let _ = out.send(Msg::Saved(uri, saved)).await;
            }
        }
        Request::SetSaved(uri, saved) => {
            let ok = api.set_saved(&uri, saved).await.is_ok();
            cache::forget(cache::LIBRARY);
            if let Some(key) = cache::page_key(&Route::Liked) {
                cache::forget(&key);
            }
            let _ = out.send(Msg::Saved(uri, if ok { saved } else { !saved })).await;
        }
        Request::Unlike(uris) => {
            let failed = api.unlike(&uris).await.err();
            cache::forget(cache::LIBRARY);
            if let Some(key) = cache::page_key(&Route::Liked) {
                cache::forget(&key);
            }
            for uri in uris {
                let _ = out.send(Msg::Saved(uri, failed.is_some())).await;
            }
            if let Some(e) = failed {
                let _ = out.send(Msg::Notice(format!("Could not remove the songs: {e}"))).await;
            }
        }
        Request::LoadLibrary => {
            if !was_signed_in {
                return;
            }
            let me = cache::load::<Me>(cache::ME, cache::ME_AGE);
            if let Some(c) = &me {
                let _ = out.send(Msg::Me(c.data.clone())).await;
            }
            if !me.is_some_and(|c| c.fresh)
                && let Ok(me) = api.me().await
            {
                cache::save(cache::ME, &me);
                let _ = out.send(Msg::Me(me)).await;
            }
            let library = cache::load::<Library>(cache::LIBRARY, cache::LIBRARY_AGE);
            if let Some(c) = &library {
                let _ = out.send(Msg::Library(c.data.clone())).await;
            }
            if !library.is_some_and(|c| c.fresh && !c.data.is_empty() && c.data.playlists.iter().all(|p| p.snapshot.is_some())) {
                reload_library(&api, &out).await;
            }
        }
        Request::LoadHome => {
            if !was_signed_in {
                return;
            }
            cached_then_fresh(&out, cache::HOME, cache::HOME_AGE, api.home(), Msg::Home, Msg::HomeFailed).await;
        }
        Request::LoadProfile => {
            if !was_signed_in {
                return;
            }
            cached_then_fresh(&out, cache::PROFILE, cache::PROFILE_AGE, api.profile(), Msg::Profile, Msg::ProfileFailed).await;
        }
        Request::MoreBy(artist, after) => {
            let more = api.more_by(&artist, &after).await.inspect_err(|e| eprintln!("more songs: {e}")).unwrap_or_default();
            let _ = out.send(Msg::MoreSongs(after, more)).await;
        }
        Request::DriftSongs { genre, artists } => drift_songs(&api, &out, genre, artists).await,
        Request::SwitchGenre => {
            let switched = api.switch_genre().await.inspect_err(|e| eprintln!("switch genre: {e}")).unwrap_or(false);
            let _ = out.send(Msg::GenreSwitched(switched)).await;
        }
        Request::Search(q) => {
            if let Ok(r) = api.search(&q).await {
                let _ = out.send(Msg::Search(q, r)).await;
            }
        }
        Request::LoadPage(route) => {
            let key = cache::page_key(&route);
            let cached = key.as_deref().and_then(|k| cache::load::<PageData>(k, cache::PAGE_AGE));
            if let Some(c) = &cached {
                let _ = out.send(Msg::Page(route.clone(), c.data.clone())).await;
                if c.fresh && c.data.complete && !c.data.is_empty() {
                    return;
                }
            }
            let mut last = None;
            let shown = cached.is_some();
            let sink = |p: PageData| {
                last = Some(p.clone());
                if !shown || p.complete {
                    let _ = out.try_send(Msg::Page(route.clone(), p));
                }
            };
            let res = match &route {
                Route::Liked => api.liked(sink).await,
                Route::Playlist(id) => api.playlist(id, sink).await,
                Route::Album(id) => api.album(id, sink).await,
                Route::Show(id) => api.show(id, sink).await,
                Route::Artist(id) => api.artist(id).await.map(sink),
                Route::Home | Route::Files(_) | Route::Library | Route::Drift | Route::NextUp | Route::Search(_) | Route::Settings | Route::Profile | Route::Lyrics => Ok(()),
            };
            match res {
                Ok(()) => {
                    if let (Some(k), Some(p)) = (&key, &last)
                        && p.complete
                    {
                        cache::save(k, p);
                    }
                }
                Err(_) if cached.is_some() => {}
                Err(e) => {
                    let _ = out.send(Msg::PageFailed(route, e.to_string())).await;
                }
            }
        }
        Request::Members(playlists) => {
            for (playlist, snapshot) in playlists {
                let key = cache::members_key(id_of(&playlist));
                let uris = match cache::load::<(String, Vec<String>)>(&key, std::time::Duration::MAX) {
                    Some(c) if c.data.0 == snapshot => c.data.1,
                    _ => match api.playlist_uris(id_of(&playlist)).await {
                        Ok(uris) => {
                            cache::save(&key, &(snapshot, uris.clone()));
                            uris
                        }
                        Err(_) => continue,
                    },
                };
                if out.send(Msg::Members(playlist, uris)).await.is_err() {
                    break;
                }
            }
        }
        Request::AddToPlaylist { playlist, name, uris } => {
            if let Some(key) = cache::page_key(&Route::Playlist(id_of(&playlist).to_owned())) {
                cache::forget(&key);
            }
            cache::forget(&cache::members_key(id_of(&playlist)));
            let text = match api.add_to_playlist(id_of(&playlist), &uris).await {
                Ok(()) => format!("Added to {name}"),
                Err(e) => format!("Could not add to {name}: {e}"),
            };
            let _ = out.send(Msg::Notice(text)).await;
        }
        Request::CreatePlaylist { name, uris } => match api.create_playlist(&name).await {
            Ok(uri) => {
                let added = if uris.is_empty() || api.add_to_playlist(id_of(&uri), &uris).await.is_ok() { uris } else { Vec::new() };
                let _ = out.send(Msg::Created { uri, name, added }).await;
                reload_library(&api, &out).await;
            }
            Err(e) => {
                let _ = out.send(Msg::Notice(format!("Could not create the playlist: {e}"))).await;
            }
        },
        Request::UpdatePlaylist(uri, changes) => {
            if let Some(key) = cache::page_key(&Route::Playlist(id_of(&uri).to_owned())) {
                cache::forget(&key);
            }
            if let Err(e) = api.update_playlist(id_of(&uri), &changes).await {
                let _ = out.send(Msg::Notice(format!("Could not save the changes: {e}"))).await;
            }
            reload_library(&api, &out).await;
            let route = Route::Playlist(id_of(&uri).to_owned());
            let sink = |p: PageData| {
                let _ = out.try_send(Msg::Page(route.clone(), p));
            };
            let _ = api.playlist(id_of(&uri), sink).await;
        }
        Request::DeletePlaylist(uri) => {
            if let Err(e) = api.set_saved(&uri, false).await {
                let _ = out.send(Msg::DeleteFailed(uri)).await;
                let _ = out.send(Msg::Notice(format!("Could not delete the playlist: {e}"))).await;
            }
            reload_library(&api, &out).await;
        }
        Request::RemoveFromPlaylist { playlist, uris, back } => {
            let id = id_of(&playlist);
            let route = Route::Playlist(id.to_owned());
            if let Some(key) = cache::page_key(&route) {
                cache::forget(&key);
            }
            cache::forget(&cache::members_key(id));
            let mut trouble = api.remove_from_playlist(id, &uris).await.err().map(|e| format!("Could not remove the song: {e}"));
            if trouble.is_none() {
                let mut lost = 0;
                for (at, uri) in &back {
                    lost += usize::from(!put_back(&api, id, uri, *at).await);
                }
                trouble = (lost > 0).then(|| format!("{lost} of the songs that should have stayed could not be put back. Check the playlist"));
            }
            if let Some(text) = trouble {
                let _ = out.send(Msg::Notice(text)).await;
                let sink = |p: PageData| {
                    let _ = out.try_send(Msg::Page(route.clone(), p));
                };
                let _ = api.playlist(id, sink).await;
            }
        }
        _ => {}
    }
    if was_signed_in && api.signed_out().await {
        let _ = out.send(Msg::Auth { signed_in: false, error: None }).await;
    }
}

async fn cached_then_fresh<T: Serialize + DeserializeOwned + Emptiness>(
    out: &async_channel::Sender<Msg>,
    key: &str,
    max_age: std::time::Duration,
    fetch: impl Future<Output = anyhow::Result<T>>,
    loaded: fn(T) -> Msg,
    failed: fn(String) -> Msg,
) {
    let cached = cache::load::<T>(key, max_age);
    let (shown, fresh) = (cached.is_some(), cached.as_ref().is_some_and(|c| c.fresh && !c.data.is_empty()));
    if let Some(c) = cached {
        let _ = out.send(loaded(c.data)).await;
    }
    if fresh {
        return;
    }
    match fetch.await {
        Ok(data) => {
            cache::save(key, &data);
            let _ = out.send(loaded(data)).await;
        }
        Err(e) if !shown => {
            let _ = out.send(failed(e.to_string())).await;
        }
        Err(_) => {}
    }
}

fn not_on_the_list(e: &anyhow::Error) -> bool {
    e.to_string().ends_with(&reqwest::StatusCode::FORBIDDEN.to_string())
}

async fn meet(http: &reqwest::Client, unsure: &std::sync::Mutex<Option<jam::auth::Visitor>>) -> Result<Plan, String> {
    let said = |e: anyhow::Error| e.to_string();
    let leg = jam::auth::leg().map_err(said)?;
    crate::web_api::auth::open_browser(leg.url()).map_err(said)?;
    let visitor = jam::auth::meet(http, leg).await.map_err(said)?;
    match visitor.plan {
        Plan::Premium => jam::auth::keep(visitor).await.map(|_| Plan::Premium).map_err(said),
        Plan::Free => Ok(Plan::Free),
        Plan::Unknown => {
            *unsure.lock().unwrap() = Some(visitor);
            Ok(Plan::Unknown)
        }
    }
}

async fn sign_in(api: &WebApi, http: &reqwest::Client, out: &async_channel::Sender<Msg>) -> bool {
    let jam = (!jam::auth::has_credentials()).then(jam::auth::leg).and_then(Result::ok);
    let restarted = |e: &anyhow::Error| e.to_string() == crate::web_api::auth::SIGN_IN_RESTARTED;
    let mut welcome = true;
    if api.signed_out().await {
        match api.sign_in(jam.as_ref().map(|j| j.url().to_owned())).await {
            Ok(()) => {
                welcome = !api.me().await.is_err_and(|e| not_on_the_list(&e));
                if !welcome {
                    #[cfg(target_os = "android")]
                    crate::web_player::stop();
                    api.sign_out().await;
                }
                get_player_ready(api);
                let error = (!welcome).then(|| NOT_ON_THE_LIST.to_owned());
                let _ = out.send(Msg::Auth { signed_in: welcome, error }).await;
            }
            Err(e) if restarted(&e) => return false,
            Err(e) => {
                let _ = out.send(Msg::Auth { signed_in: false, error: Some(e.to_string()) }).await;
                return false;
            }
        }
    } else if let Some(leg) = &jam
        && crate::web_api::auth::open_browser(leg.url()).is_err()
    {
        return true;
    }
    if let Some(leg) = jam
        && let Err(e) = jam::auth::finish(http, leg).await
    {
        if restarted(&e) {
            return false;
        }
        if e.to_string() == jam::auth::NEEDS_PREMIUM {
            let _ = out.send(Msg::Met(Ok(Plan::Free))).await;
            return false;
        }
        let _ = out.send(Msg::Notice("Jam is not signed in yet. You can sign in from the Jam card.".into())).await;
    }
    welcome
}

async fn reload_library(api: &WebApi, out: &async_channel::Sender<Msg>) {
    let msg = match api.library().await {
        Ok(l) => {
            cache::save(cache::LIBRARY, &l);
            Msg::Library(l)
        }
        Err(e) => Msg::Notice(format!("Could not load your library: {e}")),
    };
    let _ = out.send(msg).await;
}

fn next_poll(remote: Option<&Remote>, focused: bool) -> Option<u64> {
    let playing = remote.filter(|r| r.status == crate::player::Status::Playing);
    match (playing, focused) {
        (Some(_), true) => Some(REMOTE_POLL_SECS),
        (Some(r), false) => {
            let duration = r.item.as_ref().and_then(|i| i.decorations.playback.as_ref()).map_or(0., |p| p.duration_ms);
            let left = ((duration - r.position.position_ms) / 1000.).max(0.) as u64 + 2;
            Some(left.clamp(REMOTE_POLL_SECS, BACKGROUND_POLL_SECS))
        }
        (None, true) => Some(IDLE_POLL_SECS),
        (None, false) => None,
    }
}

async fn poll_remote(api: WebApi, out: async_channel::Sender<Msg>, mut focus: tokio::sync::watch::Receiver<bool>) {
    loop {
        let mut remote = None;
        let signed_in = !api.signed_out().await;
        if signed_in && let Ok(r) = api.remote_state().await {
            remote = r.clone();
            if out.send(Msg::Remote(r)).await.is_err() {
                break;
            }
        }
        if signed_in && api.signed_out().await {
            let _ = out.send(Msg::Auth { signed_in: false, error: None }).await;
        }
        let Some(secs) = next_poll(remote.as_ref(), *focus.borrow_and_update()) else {
            if focus.wait_for(|active| *active).await.is_err() {
                break;
            }
            continue;
        };
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(secs)) => {}
            changed = focus.changed() => if changed.is_err() { break },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{Decorations, EntityPlayback, Position, Status};

    #[test]
    fn a_refusal_is_told_apart_from_a_lost_connection() {
        let refused = |s: reqwest::StatusCode| not_on_the_list(&anyhow::anyhow!("GET /me: {s}"));
        assert!(refused(reqwest::StatusCode::FORBIDDEN));
        assert!(!refused(reqwest::StatusCode::BAD_GATEWAY) && !not_on_the_list(&anyhow::anyhow!("no network")));
    }

    fn playing(at_ms: f64, status: Status) -> Remote {
        let item = Entity {
            decorations: Decorations { playback: Some(EntityPlayback { duration_ms: 200_000. }), ..Default::default() },
            ..Default::default()
        };
        Remote {
            device: "Phone".into(),
            status,
            item: Some(item),
            position: Position { position_ms: at_ms, timestamp_ms: 0., speed: 1. },
            volume: None,
            options: Default::default(),
            upcoming: Vec::new(),
        }
    }

    #[test]
    fn polling_slows_when_nobody_watches() {
        let early = playing(10_000., Status::Playing);
        let near_end = playing(190_000., Status::Playing);
        let paused = playing(10_000., Status::Paused);
        assert_eq!(next_poll(Some(&early), true), Some(REMOTE_POLL_SECS));
        assert_eq!(next_poll(Some(&early), false), Some(BACKGROUND_POLL_SECS));
        assert_eq!(next_poll(Some(&near_end), false), Some(12));
        assert_eq!(next_poll(Some(&paused), true), Some(IDLE_POLL_SECS));
        assert_eq!(next_poll(Some(&paused), false), None);
        assert_eq!(next_poll(None, false), None);
    }
}
