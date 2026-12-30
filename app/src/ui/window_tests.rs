use gpui::{AppContext, Bounds, Modifiers, Pixels, Point, TestAppContext, TouchPhase, VisualTestContext, point, px, size};

use super::SideTab;
use super::overlay::Overlay;
use super::popup::{Popup, Say};
use super::settings::Tab;
use super::shell::Shell;
use super::stage::Stage;
use engine::keybinds::Act;
use engine::backend::{Backend, Msg, Request};
use engine::look::{Backdrop, Layout, Look, Mini, MiniStyle, Picture, Place, PopupStyle, Theme};
use engine::nav::Route;
use engine::player::soloist::Update;
use engine::player::{Decorations, Entity as Song, Event, Health, Identity};
use engine::setup::Step;
use engine::update::Found;
use engine::web_api::library::{Card, Header, Home, Library, Me, Named, PageData, Profile, Recent, SearchResults, Track};

type Asked = async_channel::Receiver<Request>;

const LONG: &str = "A name that goes on for much longer than anybody expected it to when the window was drawn";

fn cards(kind: &str, n: usize) -> Vec<Card> {
    let name = |i: usize| if i % 3 == 0 { LONG.to_owned() } else { format!("{kind} {i}") };
    (0..n).map(|i| Card { uri: format!("spotify:{kind}:{i}"), name: name(i), subtitle: LONG.into(), round: kind == "artist", ..Default::default() }).collect()
}

fn tracks(n: usize) -> Vec<Track> {
    let named = |name: &str, uri: &str| Named { name: name.into(), uri: uri.into() };
    (0..n)
        .map(|i| Track {
            uri: format!("spotify:track:{i}"),
            name: if i % 4 == 0 { LONG.into() } else { format!("Song {i}") },
            artists: vec![named("Somebody", "spotify:artist:1")],
            album: Some(named(LONG, "spotify:album:1")),
            duration_ms: 200_000,
            added: "2025-12-01T00:00:00Z".into(),
            ..Default::default()
        })
        .collect()
}

fn page(uri: &str, title: &str) -> PageData {
    let header = Header { uri: uri.into(), kind: "Playlist".into(), title: title.into(), meta: "207 songs".into(), description: LONG.into(), ..Default::default() };
    PageData { header, tracks: tracks(207), shelves: vec![("Albums".into(), cards("album", 9))], complete: true }
}

fn routes() -> Vec<(Route, Tab)> {
    let open = [Route::Home, Route::Liked, Route::Playlist("1".into()), Route::Artist("1".into()), Route::Search(String::new()), Route::Search("song".into()), Route::Profile, Route::Lyrics, Route::Drift];
    open.into_iter().map(|r| (r, Tab::Look)).chain(Tab::all().map(|t| (Route::Settings, t))).collect()
}

fn open(cx: &mut TestAppContext, (route, tab): (Route, Tab), library: bool, side: bool, room: (f32, f32)) -> (gpui::Entity<Shell>, Asked, &mut VisualTestContext) {
    let (requests, asked) = async_channel::unbounded();
    let (_, messages) = async_channel::unbounded();
    let (_, stopped) = async_channel::unbounded();
    let (stage, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| Shell::new(Backend { requests, messages, stopped }, cx));
        shell.update(cx, |shell, cx| {
            shell.lib_open = library;
            (shell.settings.more, shell.settings.inside) = (true, true);
            shell.model.update(cx, |m, _| {
                m.prefs = Default::default();
                // Most tests are about Liquid glass. `every_layout_fits` goes through the others.
                m.prefs.look.layout = Layout::Glass;
                m.prefs.notify_track_change = true;
                m.setup.status.client_id = true;
                m.playback.health = Health::Running;
                m.playback.logged_in = Some(true);
                m.playback.signed_in = Some(true);
                m.playback.item = Some(Song { uri: "spotify:track:1".into(), ..Default::default() });
                m.me = Some(Me { id: "me".into(), name: "Somebody".into(), ..Default::default() });
                m.library = Some(Library { playlists: cards("playlist", 40), artists: cards("artist", 30), albums: cards("album", 5), ..Default::default() });
                m.home = Some(Home { recent: tracks(20).into_iter().map(|track| Recent { context: None, track }).collect(), top: tracks(10) });
                m.profile = Some(Profile { artists: cards("artist", 10), tracks: tracks(10) });
                m.search = Some(("song".into(), SearchResults { tracks: tracks(10), artists: cards("artist", 10), albums: cards("album", 10), playlists: cards("playlist", 10), ..Default::default() }));
                m.prefs.recent_searches = vec!["moon".into(), LONG.into(), "rain".into()];
                m.pages.insert(Route::Liked, page("spotify:user:me:collection", "Liked Songs"));
                m.pages.insert(Route::Playlist("1".into()), page("spotify:playlist:1", LONG));
                m.pages.insert(Route::Artist("1".into()), page("spotify:artist:1", "Somebody"));
                m.side_open = side;
                m.side_tab = SideTab::Queue;
                m.settings_tab = tab;
                m.navigate(route);
            });
        });
        Stage::around(shell, window, cx)
    });
    let shell = stage.read_with(cx, |s, _| s.shell.clone());
    cx.simulate_resize(size(px(room.0), px(room.1)));
    redraw(cx);
    (shell, asked, cx)
}

fn redraw(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn place(cx: &mut VisualTestContext, name: &'static str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(name)
}

fn near(a: Pixels, b: f32) -> bool {
    (f32::from(a) - b).abs() < 1.5
}

fn every_page_fits(cx: &mut TestAppContext, room: (f32, f32), (library, side): (bool, bool), look: Look) {
    cx.update(|cx| cx.set_reduce_motion(true));
    for at in routes() {
        let what = format!("{at:?} in {room:?}, library {library}, side {side}");
        let lyrics_only = at.0 == Route::Lyrics;
        let (shell, _, cx) = open(cx, at, library, side, room);
        shell.update(cx, |s, cx| {
            s.model.update(cx, |m, _| {
                m.prefs.look = look.clone();
                m.prefs.overlay = true;
            });
            s.match_look(cx);
        });
        redraw(cx);
        let mut spot = |name| place(cx, name);
        let (rail, main, player) = (spot("rail").expect("no rail"), spot("main").expect("no main"), spot("player").expect("no player"));
        assert!(near(rail.left(), 12.) && near(rail.size.width, 68.) && near(rail.bottom(), room.1 - 12.), "{what}: rail {rail:?}");
        assert!(near(player.bottom(), room.1 - 16.) && near(player.size.height, 80.), "{what}: player {player:?}");
        assert!(player.left() >= main.left() && player.right() <= px(room.0), "{what}: player {player:?} main {main:?}");
        assert!(f32::from(main.size.width) > 300., "{what}: main {main:?}");
        let crowded = library && side && room.0 < 1200.;
        if library && !crowded {
            let shelf = spot("lib-w").expect("no library");
            assert!(shelf.left() >= rail.right() && shelf.right() <= main.left() && shelf.right() <= player.left(), "{what}: library {shelf:?}");
        }
        if crowded {
            let wide = ["lib-w", "side-w"].map(|name| spot(name).is_some_and(|b| b.size.width > px(100.)));
            assert!(wide[0] != wide[1], "{what}: one of the two makes room for the page, {wide:?}");
        }
        for name in ["lib-body", "side-body"] {
            let Some(body) = spot(name) else { continue };
            assert!(f32::from(body.size.width) > 300. && f32::from(body.size.height) > room.1 - 200., "{what}: {name} {body:?}");
        }
        if side && !crowded {
            let card = spot("side-w").expect("no side card");
            assert!(card.left() >= main.right() && near(card.right(), room.0 - 12.) && card.bottom() <= player.top(), "{what}: side {card:?}");
        }
        for name in ["home-song", "home-liked", "home-lyrics", "search", "findings", "settings", "settings-tabs", "songs", "actions", "lyrics", "lyrics-song"] {
            let Some(part) = spot(name) else { continue };
            let (left, right) = (main.left() + px(20.), main.right() - px(20.));
            assert!(part.left() >= left && part.right() <= right, "{what}: {name} {part:?} sticks out of {main:?}");
            assert!(part.size.width > px(120.), "{what}: {name} is only {part:?}");
        }
        if lyrics_only {
            assert!(spot("lyrics-song").is_none_or(|b| b.bottom() <= player.top()), "{what}: the cover runs under the player");
        }
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

fn glass() -> Look {
    Look { layout: Layout::Glass, ..Default::default() }
}

fn letters(theme: Theme) -> Look {
    Look { theme, layout: Layout::Glass, text_pct: 120, backdrop: Backdrop::Picture, picture: Some(Picture { name: LONG.into(), stamp: 1, moves: true }), ..Default::default() }
}

macro_rules! every_page_fits {
    ($($name:ident: $room:expr, $panels:expr, $look:expr;)+) => {
        $(#[gpui::test]
        fn $name(cx: &mut TestAppContext) {
            every_page_fits(cx, $room, $panels, $look);
        })+
    };
}

every_page_fits! {
    every_page_fits_a_usual_window: (1280., 800.), (false, false), glass();
    every_page_fits_a_usual_window_with_the_library: (1280., 800.), (true, false), glass();
    every_page_fits_a_usual_window_with_the_side: (1280., 800.), (false, true), glass();
    every_page_fits_a_usual_window_with_both: (1280., 800.), (true, true), glass();
    every_page_fits_a_small_window: (1100., 640.), (false, false), glass();
    every_page_fits_a_small_window_with_the_library: (1100., 640.), (true, false), glass();
    every_page_fits_a_small_window_with_the_side: (1100., 640.), (false, true), glass();
    every_page_fits_a_small_window_with_both: (1100., 640.), (true, true), glass();
    every_page_fits_a_big_window: (1920., 1080.), (false, false), glass();
    every_page_fits_a_big_window_with_the_library: (1920., 1080.), (true, false), glass();
    every_page_fits_a_big_window_with_the_side: (1920., 1080.), (false, true), glass();
    every_page_fits_a_big_window_with_both: (1920., 1080.), (true, true), glass();
    every_page_fits_big_letters_in_daylight: (1100., 640.), (true, false), letters(Theme::Daylight);
    every_page_fits_big_letters_beside_the_queue: (1280., 800.), (true, true), letters(Theme::ALL[2]);
}

/// Everything a layout has to do in any window: nothing sticks out, and the player stays in reach.
fn every_layout_fits(cx: &mut TestAppContext, layout: Layout, room: (f32, f32)) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let more = [(Route::Library, Tab::Look), (Route::NextUp, Tab::Look), (Route::Files(engine::files::ALL.into()), Tab::Look)];
    for at in routes().into_iter().chain(more) {
        for side in [false, true] {
            let what = format!("{layout:?} {at:?} in {room:?}, side {side}");
            let (shell, _, cx) = open(cx, at.clone(), false, side, room);
            shell.update(cx, |s, cx| {
                s.model.update(cx, |m, _| {
                    m.prefs.look = Look { layout, ..Default::default() };
                    m.prefs.overlay = false;
                });
                s.match_look(cx);
            });
            redraw(cx);
            let all = Bounds { origin: point(px(0.), px(0.)), size: size(px(room.0), px(room.1)) };
            let inside = |part: Bounds<Pixels>, of: Bounds<Pixels>| part.left() >= of.left() - px(1.) && part.right() <= of.right() + px(1.) && part.top() >= of.top() - px(1.) && part.bottom() <= of.bottom() + px(1.);
            let main = place(cx, "main").unwrap_or_else(|| panic!("{what}: no page"));
            let player = place(cx, "player").unwrap_or_else(|| panic!("{what}: no player"));
            assert!(inside(player, all) && inside(main, all), "{what}: player {player:?}, page {main:?}");
            assert!(main.size.width >= px(460.) && main.size.height >= px(360.), "{what}: page {main:?}");
            for name in ["menu", "next", "side-body"] {
                let Some(part) = place(cx, name) else { continue };
                assert!(inside(part, all), "{what}: {name} {part:?}");
                let clear = part.right() <= main.left() + px(1.) || part.left() >= main.right() - px(1.);
                assert!(clear, "{what}: {name} {part:?} covers {main:?}");
            }
            for name in ["home-song", "home-drift", "home-place-0", "search", "findings", "settings", "settings-tabs", "settings-find", "songs", "actions", "lyrics", "lyrics-song", "drift-go"] {
                let Some(part) = place(cx, name) else { continue };
                assert!(part.left() >= main.left() + px(8.) && part.right() <= main.right() - px(8.), "{what}: {name} {part:?} sticks out of {main:?}");
            }
            // The dial goes from edge to edge.
            assert!(place(cx, "dial").is_none_or(|dial| inside(dial, main)), "{what}: the dial");
            cx.update(|window, _| window.remove_window());
            cx.run_until_parked();
        }
    }
}

macro_rules! every_layout_fits {
    ($($name:ident: $layout:expr, $room:expr;)+) => {
        $(#[gpui::test]
        fn $name(cx: &mut TestAppContext) {
            every_layout_fits(cx, $layout, $room);
        })+
    };
}

every_layout_fits! {
    calm_fits_a_small_window: Layout::Calm, (1100., 640.);
    calm_fits_a_usual_window: Layout::Calm, (1280., 800.);
    calm_fits_a_big_window: Layout::Calm, (1920., 1080.);
    library_fits_a_small_window: Layout::Library, (1100., 640.);
    library_fits_a_usual_window: Layout::Library, (1280., 800.);
    library_fits_a_big_window: Layout::Library, (1920., 1080.);
    stage_fits_a_small_window: Layout::Stage, (1100., 640.);
    stage_fits_a_usual_window: Layout::Stage, (1280., 800.);
    stage_fits_a_big_window: Layout::Stage, (1920., 1080.);
    tiles_fit_a_small_window: Layout::Tiles, (1100., 640.);
    tiles_fit_a_usual_window: Layout::Tiles, (1280., 800.);
    tiles_fit_a_big_window: Layout::Tiles, (1920., 1080.);
}

#[gpui::test]
fn picking_a_layout_changes_the_window_at_once(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, _, cx) = open(cx, (Route::Settings, Tab::Look), false, false, (1280., 800.));
    for (i, &layout) in Layout::ALL.iter().enumerate() {
        shell.update(cx, |s, cx| {
            s.main_scroll.set_offset(Default::default());
            cx.notify();
        });
        redraw(cx);
        let name: &'static str = Box::leak(format!("layout-{i}").into_boxed_str());
        press(name, cx);
        assert_eq!(shell.read_with(cx, |s, cx| s.model.read(cx).prefs.look.layout), layout);
        assert_eq!(place(cx, "rail").is_some(), layout == Layout::Glass, "{layout:?}");
        assert!(place(cx, name).is_some(), "the settings stay open in {layout:?}");
    }
}

#[gpui::test]
fn the_menu_only_leads_home_and_to_the_settings_during_sign_in(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    for &layout in Layout::ALL {
        let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
        shell.update(cx, |s, cx| {
            s.model.update(cx, |m, _| m.prefs.look.layout = layout);
            s.match_look(cx);
        });
        redraw(cx);
        let (stays, leaves) = match layout {
            Layout::Glass => (["rail-home", "rail-settings"], ["rail-search", "rail-drift", "rail-library"]),
            _ => (["go-home", "go-settings"], ["go-drift", if layout == Layout::Library { "lib-all" } else { "go-library" }, "top-search"]),
        };
        assert!(stays.iter().chain(&leaves).all(|name| place(cx, name).is_some()), "{layout:?}");
        shell.update(cx, |s, cx| s.model.update(cx, |m, _| (m.setup.status, m.setup.begun, m.playback.signed_in) = (Default::default(), true, None)));
        redraw(cx);
        assert!(stays.iter().all(|name| place(cx, name).is_some()), "{layout:?} during sign-in");
        assert!(leaves.iter().all(|name| place(cx, name).is_none()), "{layout:?} during sign-in");
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

#[gpui::test]
fn a_setting_is_found_by_typing(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, _, cx) = open(cx, (Route::Settings, Tab::Look), false, false, (1280., 800.));
    let look_for = |text: &str, cx: &mut VisualTestContext| {
        shell.update(cx, |s, cx| s.settings.find.update(cx, |f, cx| f.set_text(text, cx)));
        redraw(cx);
    };
    look_for("autoplay", cx);
    assert!(place(cx, "set-autoplay").is_some() && place(cx, "layout-0").is_none());
    look_for("nonsense", cx);
    assert!(place(cx, "found-nothing").is_some());
    look_for("", cx);
    assert!(place(cx, "layout-0").is_some(), "the open group comes back");
}

const PARTS: [&str; 13] = ["home-song", "home-liked", "home-files", "home-lyrics", "search", "findings", "settings", "settings-tabs", "songs", "actions", "lyrics", "lyrics-song", "files-add"];

fn every_page_fits_a_tablet_window(cx: &mut TestAppContext, room: (f32, f32), text_pct: u16) {
    cx.update(|cx| cx.set_reduce_motion(true));
    engine::PRETEND.set(Some(room));
    for at in routes().into_iter().chain([(Route::Files(engine::files::ALL.into()), Tab::Look)]) {
        let what = format!("{at:?} in {room:?} with {text_pct}% letters");
        let (shell, _, cx) = open(cx, at, false, false, room);
        shell.update(cx, |s, cx| {
            s.model.update(cx, |m, _| m.prefs.look.text_pct = text_pct);
            s.match_look(cx);
        });
        redraw(cx);
        let mut spot = |name| place(cx, name);
        let (main, player) = (spot("main").expect("no main"), spot("player").expect("no player"));
        assert!(spot("nav").is_none() && spot("rail").is_some(), "{what}: a tablet has the rail");
        assert!(player.left() >= px(12.) && player.right() <= px(room.0 - 12.) && player.bottom() <= px(room.1 - 12.), "{what}: player {player:?}");
        for name in PARTS {
            let Some(part) = spot(name) else { continue };
            assert!(part.left() >= main.left() + px(11.) && part.right() <= main.right() - px(11.), "{what}: {name} {part:?} sticks out of {main:?}");
        }
        for (open_it, card) in [(0, "lib-body"), (1, "side-body"), (2, "side-body")] {
            shell.update(cx, |s, cx| {
                s.lib_open = open_it == 0;
                s.model.update(cx, |m, cx| {
                    m.side_open = open_it > 0;
                    m.side_tab = if open_it == 1 { SideTab::Playing } else { SideTab::Queue };
                    cx.notify();
                });
            });
            redraw(cx);
            let body = place(cx, card).unwrap_or_else(|| panic!("{what}: no {card}"));
            assert!(body.left() >= px(0.) && body.right() <= px(room.0) && body.bottom() <= px(room.1), "{what}: {card} {body:?}");
        }
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

macro_rules! every_page_fits_a_tablet_window {
    ($($name:ident: $room:expr, $letters:expr;)+) => {
        $(#[gpui::test]
        fn $name(cx: &mut TestAppContext) {
            every_page_fits_a_tablet_window(cx, $room, $letters);
        })+
    };
}

every_page_fits_a_tablet_window! {
    every_page_fits_a_small_tablet: (600., 960.), 100;
    every_page_fits_a_tablet: (800., 1280.), 120;
    every_page_fits_a_tablet_on_its_side: (1280., 800.), 100;
}

/// Everything a layout has to do on a phone: nothing sticks out, nothing covers the buttons, and a thumb hits all of them.
fn a_layout_fits_a_hand(cx: &mut TestAppContext, layout: Layout, rooms: &[((f32, f32), u16)]) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let more = [(Route::Library, Tab::Look), (Route::Files(engine::files::ALL.into()), Tab::Look)];
    for &(room, text_pct) in rooms {
        engine::PRETEND.set(Some(room));
        let screen = Bounds { origin: point(px(0.), px(0.)), size: size(px(room.0), px(room.1)) };
        let inside = |part: Bounds<Pixels>| part.left() >= px(-0.5) && part.top() >= px(-0.5) && part.right() <= px(room.0 + 0.5) && part.bottom() <= px(room.1 + 0.5);
        let apart = |a: Bounds<Pixels>, b: Bounds<Pixels>| a.bottom() <= b.top() + px(1.) || b.bottom() <= a.top() + px(1.) || a.right() <= b.left() + px(1.) || b.right() <= a.left() + px(1.);
        for at in routes().into_iter().chain(more.clone()) {
            let what = format!("{layout:?} {at:?} in {room:?}");
            let (shell, _, cx) = open(cx, at.clone(), false, false, room);
            shell.update(cx, |s, cx| {
                s.model.update(cx, |m, _| m.prefs.look = Look { layout, text_pct, ..Default::default() });
                s.match_look(cx);
            });
            redraw(cx);
            let hand = super::hand::now();
            let (main, nav) = (place(cx, "main").expect("no page"), place(cx, "nav").unwrap_or_else(|| panic!("{what}: no buttons")));
            assert!(inside(main) && inside(nav), "{what}: page {main:?}, buttons {nav:?}");
            assert_ne!(hand.song, super::hand::Song::None, "{what}: no song");
            let player = place(cx, "player").unwrap_or_else(|| panic!("{what}: no player"));
            if hand.song != super::hand::Song::Block {
                assert!(inside(player) && apart(player, nav), "{what}: the song {player:?} and the buttons {nav:?}");
            }
            for name in ["nav-home", "nav-search", "nav-drift", "nav-library"] {
                let button = place(cx, name).unwrap_or_else(|| panic!("{what}: no {name}"));
                assert!(inside(button) && button.size.width >= px(44.) && button.size.height >= px(44.), "{what}: {name} {button:?}");
            }
            assert_eq!(place(cx, "nav-settings").is_some(), layout == Layout::Glass, "{what}: the settings are on Home in the others");
            // What is left of the page between the song and the buttons.
            let free = room.1 - hand.frame.above - hand.frame.top - hand.frame.floor;
            assert!(free >= 250. && main.size.width >= px(230.), "{what}: {free} high and {:?} wide", main.size.width);
            for name in PARTS.into_iter().chain(["home-place-0", "home-place-3", "recent-row", "block-1", "drift-go", "drift-stay", "home-settings"]) {
                let Some(part) = place(cx, name) else { continue };
                let edge = if name == "recent-row" { -0.5 } else { 7. };
                assert!(part.left() >= main.left() + px(edge) && part.right() <= main.right() - px(edge), "{what}: {name} {part:?} sticks out of {main:?}");
            }
            if at.0 == Route::Drift {
                let go = place(cx, "drift-go").expect("no button");
                assert!(go.bottom() <= px(room.1 - hand.frame.floor) && apart(go, nav), "{what}: {go:?} runs under the buttons {nav:?}");
                let (genre, dial) = (place(cx, "drift-genre").expect("no genre"), place(cx, "dial").expect("no dial"));
                assert!(genre.bottom() <= dial.top() && dial.bottom() <= go.top() && genre.top() >= px(hand.frame.above), "{what}: {genre:?}, {dial:?}, {go:?}");
            }
            if at.0 != Route::Home {
                cx.update(|window, _| window.remove_window());
                cx.run_until_parked();
                continue;
            }
            for (tab, dj) in [(SideTab::Playing, false), (SideTab::Queue, false), (SideTab::Playing, true)] {
                shell.update(cx, |s, cx| {
                    s.model.update(cx, |m, cx| {
                        (m.side_open, m.side_tab) = (true, tab);
                        m.playback.saved = Some(true);
                        m.playback.context = dj.then(|| Song { uri: super::dj::DJ.into(), ..Default::default() }.into());
                        cx.notify();
                    });
                });
                redraw(cx);
                let last = if dj { "sheet-dj" } else { "sheet-repeat" };
                assert_eq!(place(cx, "sheet-shuffle").is_some(), !dj, "{what}: the DJ allows no shuffle");
                for name in ["sheet-close", "sheet-more", "sheet-prev", "sheet-play", "sheet-next", last, "sheet-like", "sheet-next-up", "sheet-lyrics", "sheet-devices", "sleep"] {
                    let button = place(cx, name).unwrap_or_else(|| panic!("{what}: no {name}"));
                    assert!(inside(button) && button.size.width >= px(44.) && button.size.height >= px(44.), "{what}: {name} {button:?}");
                    let above = place(cx, "sheet-side").expect("no cover");
                    assert!(apart(button, above), "{what}: {name} {button:?} runs into {above:?}");
                }
            }
            for (open, card) in [(super::player_bar::Open::Shuffle, "ways"), (super::player_bar::Open::Sleep, "sleep-card"), (super::player_bar::Open::More, "more-card")] {
                shell.update(cx, |s, cx| s.open_sheet(open, cx));
                redraw(cx);
                let part = place(cx, card).unwrap_or_else(|| panic!("{what}: no {card}"));
                assert!(inside(part) && part.size.height > px(150.), "{what}: {card} {part:?} in {screen:?}");
            }
            shell.update(cx, |s, cx| s.close_sheet(cx));
            redraw(cx);
            assert!(place(cx, "more-card").is_none() && place(cx, "sheet-shade").is_none(), "{what}: the sheet closes");
            cx.update(|window, _| window.remove_window());
            cx.run_until_parked();
        }
    }
}

macro_rules! a_layout_fits_a_hand {
    ($($name:ident, $lying:ident: $layout:expr;)+) => {
        $(#[gpui::test]
        fn $name(cx: &mut TestAppContext) {
            a_layout_fits_a_hand(cx, $layout, &[((320., 568.), 100), ((360., 640.), 120), ((390., 844.), 100), ((412., 915.), 120)]);
        }
        #[gpui::test]
        fn $lying(cx: &mut TestAppContext) {
            a_layout_fits_a_hand(cx, $layout, &[((891., 411.), 100), ((640., 360.), 100)]);
        })+
    };
}

a_layout_fits_a_hand! {
    calm_fits_a_phone, calm_fits_a_phone_on_its_side: Layout::Calm;
    library_fits_a_phone, library_fits_a_phone_on_its_side: Layout::Library;
    stage_fits_a_phone, stage_fits_a_phone_on_its_side: Layout::Stage;
    glass_fits_a_phone, glass_fits_a_phone_on_its_side: Layout::Glass;
    tiles_fit_a_phone, tiles_fit_a_phone_on_its_side: Layout::Tiles;
}

#[gpui::test]
fn the_song_above_the_page_makes_room_when_it_has_to(cx: &mut TestAppContext) {
    use super::hand::Song as Shows;
    cx.update(|cx| cx.set_reduce_motion(true));
    engine::PRETEND.set(Some((390., 844.)));
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (390., 844.));
    shell.update(cx, |s, cx| {
        s.model.update(cx, |m, _| m.prefs.look.layout = Layout::Stage);
        s.match_look(cx);
    });
    redraw(cx);
    let now = || super::hand::now().song;
    assert_eq!(now(), Shows::Big);
    press("song-size", cx);
    assert_eq!(now(), Shows::Row, "the handle makes it small");
    press("song-size", cx);
    assert_eq!(now(), Shows::Big, "and big again");
    press("nav-search", cx);
    assert_eq!(now(), Shows::Row, "a search needs the room");
    press("nav-drift", cx);
    assert_eq!(now(), Shows::Big);
    press("song-cover", cx);
    assert!(place(cx, "sheet").is_some(), "the cover opens the big player");
}

#[gpui::test]
fn the_blocks_on_a_phone_swap_places(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    engine::PRETEND.set(Some((390., 844.)));
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (390., 844.));
    shell.update(cx, |s, cx| {
        s.model.update(cx, |m, _| m.prefs.look.layout = Layout::Tiles);
        s.match_look(cx);
    });
    redraw(cx);
    press("edit-blocks", cx);
    press("block-1", cx);
    press("block-3", cx);
    assert_eq!(shell.read_with(cx, |s, cx| s.model.read(cx).prefs.tiles())[..4], [0, 3, 2, 1]);
    press("edit-blocks", cx);
    press("block-1", cx);
    assert!(matches!(shell.read_with(cx, |s, cx| s.model.read(cx).history.current().clone()), Route::Files(_)), "now your files are there");
}

#[gpui::test]
fn a_phone_opens_one_group_of_settings_at_a_time(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_reduce_motion(true);
        super::shell::bind_keys(cx);
    });
    engine::PRETEND.set(Some((390., 844.)));
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (390., 844.));
    press("nav-settings", cx);
    assert!(place(cx, "quick-shuffle").is_some() && place(cx, "settings-back").is_none());
    let before = shell.read_with(cx, |s, cx| s.model.read(cx).prefs.look.theme);
    press("quick-theme", cx);
    assert_ne!(shell.read_with(cx, |s, cx| s.model.read(cx).prefs.look.theme), before);
    press("quick-shuffle", cx);
    assert!(place(cx, "ways").is_some());
    cx.simulate_keystrokes("escape");
    redraw(cx);
    assert!(place(cx, "ways").is_none() && place(cx, "quick-shuffle").is_some(), "Back closes the sheet first");
    press("settings-look", cx);
    assert!(place(cx, "settings-find").is_some());
    cx.simulate_keystrokes("escape");
    redraw(cx);
    cx.simulate_keystrokes("escape");
    redraw(cx);
    assert!(place(cx, "settings-find").is_none() && place(cx, "quick-shuffle").is_some(), "Back closes the search");
    press("settings-tab-1", cx);
    assert!(place(cx, "settings-back").is_some() && place(cx, "quick-shuffle").is_none());
    cx.simulate_keystrokes("escape");
    redraw(cx);
    assert!(place(cx, "quick-shuffle").is_some(), "then the group");
    cx.simulate_keystrokes("escape");
    redraw(cx);
    assert_eq!(shell.read_with(cx, |s, cx| s.model.read(cx).history.current().clone()), Route::Home, "then the page");
}

#[gpui::test]
fn back_closes_one_thing_at_a_time(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_reduce_motion(true);
        super::text_input::bind_keys(cx);
        super::shell::bind_keys(cx);
    });
    engine::PRETEND.set(Some((411., 891.)));
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (411., 891.));
    let back = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("escape");
        redraw(cx);
    };
    let route = |cx: &mut VisualTestContext| shell.read_with(cx, |s, cx| s.model.read(cx).history.current().clone());
    press("nav-search", cx);
    assert_eq!(route(cx), Route::Search(String::new()));
    press("nav-library", cx);
    assert!(place(cx, "lib-body").is_some());
    press("mini-next", cx);
    assert!(place(cx, "sheet").is_none(), "skipping on the small player leaves the big one closed");
    press("player", cx);
    assert!(place(cx, "sheet").is_some(), "the small player opens the big one");
    shell.update(cx, |s, cx| {
        s.bar.update(cx, |bar, cx| {
            bar.show(Some(super::player_bar::Open::Sleep), cx);
        })
    });
    redraw(cx);
    let card = place(cx, "sleep-card").expect("no sleep timer");
    assert!(card.left() >= px(8.) && card.right() <= px(411. - 8.), "{card:?}");
    back(cx);
    assert!(place(cx, "sleep-card").is_none() && place(cx, "sheet").is_some(), "Back closes the sleep timer before the player");
    back(cx);
    assert!(place(cx, "sheet").is_none() && place(cx, "lib-body").is_some(), "first the player closes");
    back(cx);
    assert!(place(cx, "lib-body").is_none(), "then the library");
    assert_eq!(route(cx), Route::Search(String::new()));
    back(cx);
    assert_eq!(route(cx), Route::Home, "then the page");
    press("nav-search", cx);
    assert!(!typing(cx), "opening the page leaves the keyboard closed");
    press("nav-search", cx);
    assert!(typing(cx), "a second tap is for typing");
    cx.simulate_input("moon");
    redraw(cx);
    back(cx);
    assert!(!typing(cx), "Back puts the keyboard away");
    assert_eq!(route(cx), Route::Search("moon".into()), "and changes nothing else");
}

fn typing(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| super::text_input::typing(window).is_some())
}

fn touch(cx: &mut VisualTestContext, phase: TouchPhase, position: Point<Pixels>) {
    cx.simulate_event(gpui::TouchEvent { id: gpui::TouchId(1), phase, position, predicted_position: None, force: None });
}

#[gpui::test]
fn a_finger_presses_what_it_holds_and_nothing_while_it_scrolls(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    engine::PRETEND.set(Some((411., 891.)));
    let (shell, asked, cx) = open(cx, (Route::Liked, Tab::Look), false, false, (411., 891.));
    let settings = place(cx, "nav-settings").unwrap().center();
    touch(cx, TouchPhase::Started, settings);
    assert!(!super::touch::pressing(), "it could still become a scroll");
    wait(cx, 100);
    assert!(super::touch::pressing());
    touch(cx, TouchPhase::Ended, settings);
    redraw(cx);
    assert!(!super::touch::pressing(), "nothing stays behind");
    assert_eq!(shell.read_with(cx, |s, cx| s.model.read(cx).history.current().clone()), Route::Settings);

    shell.update(cx, |s, cx| s.go(Route::Liked, cx));
    redraw(cx);
    while asked.try_recv().is_ok() {}
    let row = place(cx, "songs").unwrap().center();
    touch(cx, TouchPhase::Started, row);
    wait(cx, 100);
    assert!(super::touch::pressing());
    touch(cx, TouchPhase::Moved, row - point(px(0.), px(60.)));
    assert!(!super::touch::pressing(), "a scroll presses nothing");
    touch(cx, TouchPhase::Moved, row - point(px(0.), px(200.)));
    redraw(cx);
    touch(cx, TouchPhase::Ended, row - point(px(0.), px(200.)));
    redraw(cx);
    assert!(shell.read_with(cx, |s, _| s.list_scroll.logical_scroll_top().item_ix > 0));
    assert!(!std::iter::from_fn(|| asked.try_recv().ok()).any(|r| matches!(r, Request::PlayIn(_))), "and starts no song");
}

#[gpui::test]
fn holding_a_song_opens_its_menu_and_letting_go_keeps_it(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    engine::PRETEND.set(Some((411., 891.)));
    let (shell, asked, cx) = open(cx, (Route::Liked, Tab::Look), false, false, (411., 891.));
    while asked.try_recv().is_ok() {}
    let row = place(cx, "songs").unwrap().center();
    touch(cx, TouchPhase::Started, row);
    wait(cx, 700);
    redraw(cx);
    assert!(shell.read_with(cx, |s, _| s.menu.is_some()));
    touch(cx, TouchPhase::Ended, row);
    redraw(cx);
    assert!(shell.read_with(cx, |s, _| s.menu.is_some()), "it waits for a choice");
    assert!(!super::touch::pressing());
    assert!(!std::iter::from_fn(|| asked.try_recv().ok()).any(|r| matches!(r, Request::PlayIn(_))));

    shell.update(cx, |s, _| s.menu = None);
    redraw(cx);
    let settings = place(cx, "nav-settings").unwrap().center();
    touch(cx, TouchPhase::Started, settings);
    wait(cx, 700);
    touch(cx, TouchPhase::Ended, settings);
    redraw(cx);
    assert_eq!(shell.read_with(cx, |s, cx| s.model.read(cx).history.current().clone()), Route::Settings, "a slow tap where no menu is still counts");
}

#[gpui::test]
fn a_song_list_goes_back_to_its_top_until_something_stops_it(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    for room in [(1280., 800.), (411., 891.), (891., 411.)] {
        engine::PRETEND.set((room.0 != 1280.).then_some(room));
        let (shell, _, cx) = open(cx, (Route::Liked, Tab::Look), false, false, room);
        let top = |cx: &mut VisualTestContext| shell.read_with(cx, |s, _| s.list_scroll.logical_scroll_top().item_ix);
        assert!(place(cx, "to-top").is_none(), "nothing to go back to");
        shell.update(cx, |s, _| s.list_scroll.scroll_to(gpui::ListOffset { item_ix: 90, offset_in_item: px(0.) }));
        redraw(cx);
        let (button, songs, player) = (place(cx, "to-top").expect("no button"), place(cx, "songs").unwrap(), place(cx, "player").unwrap());
        assert!((button.bottom() <= player.top() || button.left() >= player.right()) && button.right() <= songs.right() && button.top() > songs.top(), "{button:?} in {songs:?} over {player:?}");
        cx.update(|_, cx| cx.set_reduce_motion(false));
        press("to-top", cx);
        assert!(shell.read_with(cx, |s, _| s.climb.going()));
        cx.simulate_click(songs.center(), Modifiers::none());
        redraw(cx);
        assert!(!shell.read_with(cx, |s, _| s.climb.going()) && top(cx) > 0, "a click stops it on the way");
        assert_eq!(picked(&shell, cx), "", "and does nothing else");
        cx.update(|_, cx| cx.set_reduce_motion(true));
        press("to-top", cx);
        assert_eq!(top(cx), 0);
        assert!(place(cx, "to-top").is_none(), "it leaves at the top");
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

#[gpui::test]
fn a_search_in_a_song_list_stays_on_the_screen_of_a_phone(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    for wide in [320., 384., 411.] {
        engine::PRETEND.set(Some((wide, 891.)));
        let (shell, _, cx) = open(cx, (Route::Liked, Tab::Look), false, false, (wide, 891.));
        for from in [0, 40] {
            shell.update(cx, |s, cx| {
                s.filter.update(cx, |f, cx| f.set_text("o", cx));
                s.list_scroll.scroll_to(gpui::ListOffset { item_ix: from, offset_in_item: px(0.) });
                cx.notify();
            });
            redraw(cx);
            redraw(cx);
            let (find, songs) = (place(cx, "find").expect("no field"), place(cx, "songs").unwrap());
            assert!(find.right() <= songs.right() + px(1.) && find.size.width >= px(44.), "{find:?} in {songs:?}, scrolled to {from}");
            assert_eq!(shell.read_with(cx, |s, _| s.folded), from > 0);
        }
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

#[gpui::test]
fn the_keyboard_covers_nothing_that_is_needed(cx: &mut TestAppContext) {
    const KEYS: f32 = 330.;
    cx.update(|cx| cx.set_reduce_motion(true));
    engine::PRETEND.set(Some((411., 891.)));
    let (shell, _, cx) = open(cx, (Route::Search(String::new()), Tab::Look), false, false, (411., 891.));
    let nav = place(cx, "nav").unwrap();
    press("nav-search", cx);
    super::room::KEYS.set(KEYS);
    redraw(cx);
    assert_eq!(place(cx, "nav").unwrap().bottom(), nav.bottom() - px(KEYS));
    assert!(place(cx, "player").unwrap().bottom() < place(cx, "nav").unwrap().top());
    super::room::KEYS.set(0.);
    redraw(cx);
    assert!(!typing(cx), "the field lets go when the keyboard goes away");
    assert_eq!(place(cx, "nav").unwrap(), nav);

    super::room::KEYS.set(KEYS);
    cx.update(|window, cx| shell.update(cx, |s, cx| s.edit_playlist("spotify:playlist:1".into(), "Mine".into(), String::new(), window, cx)));
    redraw(cx);
    let card = place(cx, "dialog-card").expect("no dialog");
    assert!(card.top() >= px(0.) && card.bottom() <= px(891. - KEYS), "{card:?}");
    assert!(!typing(cx), "nobody has tapped a field yet");
    shell.update(cx, |s, cx| {
        s.dialog = None;
        s.model.update(cx, |m, _| m.setup.editing = Some(Step::ClientId));
        s.open_settings(Tab::Account, cx);
        s.settings.more = true;
        s.go(Route::Settings, cx);
        cx.notify();
    });
    super::room::KEYS.set(0.);
    redraw(cx);
    let field = shell.read_with(cx, |s, cx| gpui::Focusable::focus_handle(s.inputs.client_id.read(cx), cx));
    cx.update(|window, cx| window.focus(&field, cx));
    redraw(cx);
    super::room::KEYS.set(KEYS);
    redraw(cx);
    let go = place(cx, "setup-client-id").expect("no button");
    assert!(go.bottom() <= px(891. - KEYS) && go.top() > px(0.), "{go:?}");
    super::room::KEYS.set(0.);
}

#[gpui::test]
fn enter_on_a_phone_searches_and_leaves_no_line_break(cx: &mut TestAppContext) {
    engine::PRETEND.set(Some((411., 891.)));
    let (shell, asked, cx) = open(cx, (Route::Search(String::new()), Tab::Look), false, false, (411., 891.));
    press("search", cx);
    let field = shell.read_with(cx, |s, _| s.search.clone());
    let commit = |cx: &mut VisualTestContext, text: &str| {
        cx.update(|window, cx| field.update(cx, |f, cx| gpui::EntityInputHandler::replace_text_in_range(f, None, text, window, cx)));
        cx.run_until_parked();
    };
    commit(cx, "moon");
    while asked.try_recv().is_ok() {}
    commit(cx, "\n");
    redraw(cx);
    assert_eq!(field.read_with(cx, |f, _| f.text().to_owned()), "moon");
    wait(cx, 1);
    assert!(std::iter::from_fn(|| asked.try_recv().ok()).any(|r| matches!(r, Request::Search(q) if q == "moon")), "without the wait for more letters");
    assert!(!typing(cx), "the results are what comes next");
}

#[gpui::test]
fn the_buttons_of_your_files_fit_a_hand(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let files = Route::Files(engine::files::ALL.into());
    for room in [(320., 568.), (411., 891.), (600., 960.), (800., 1280.), (891., 411.)] {
        engine::PRETEND.set(Some(room));
        let (shell, _, cx) = open(cx, (files.clone(), Tab::Look), false, false, room);
        shell.update(cx, |s, cx| {
            s.model.update(cx, |m, cx| {
                m.files.list = vec![engine::files::Song { uri: "file:1".into(), ..Default::default() }];
                m.pages.insert(files.clone(), page(engine::files::ALL, "Your files"));
                cx.notify();
            });
        });
        redraw(cx);
        let main = place(cx, "main").expect("no main");
        for name in ["actions", "files-add", "find"] {
            let part = place(cx, name).unwrap_or_else(|| panic!("no {name} in {room:?}"));
            assert!(part.left() >= main.left() + px(11.) && part.right() <= main.right() - px(11.), "{name} {part:?} sticks out of {main:?}");
        }
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

#[gpui::test]
fn a_scrolled_song_list_keeps_a_slim_header(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, _, cx) = open(cx, (Route::Liked, Tab::Look), false, false, (1280., 800.));
    let spots = |cx: &mut VisualTestContext| (place(cx, "songs").expect("no songs"), place(cx, "actions").expect("no buttons"));
    let (songs, _) = spots(cx);
    assert!(near(songs.top(), 56. + 196. + 32.), "{songs:?}");
    shell.update(cx, |s, _| s.list_scroll.scroll_to(gpui::ListOffset { item_ix: 40, offset_in_item: px(0.) }));
    redraw(cx);
    let (songs, actions) = spots(cx);
    assert!(near(songs.top(), 56. + 60. + 32.), "{songs:?}");
    assert!(actions.top() >= px(56.) && actions.bottom() <= songs.top(), "{actions:?} above {songs:?}");
    shell.update(cx, |s, _| s.list_scroll.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: px(0.) }));
    redraw(cx);
    assert!(near(spots(cx).0.top(), 56. + 196. + 32.), "the header comes back at the top");
}

#[gpui::test]
fn the_rail_opens_the_library_and_search_takes_typing(cx: &mut TestAppContext) {
    cx.update(|cx| {
        super::text_input::bind_keys(cx);
        super::shell::bind_keys(cx);
    });
    let (shell, asked, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
    let click = |cx: &mut VisualTestContext, y: f32| {
        cx.simulate_click(point(px(46.), px(y)), Modifiers::default());
        redraw(cx);
    };
    let route = |cx: &mut VisualTestContext| shell.read_with(cx, |s, cx| s.model.read(cx).history.current().clone());
    let spots: Vec<f32> = (0..5).map(|i| 12. + 1. + 16. + 34. + 4. + 24. + i as f32 * 52.).collect();
    click(cx, spots[3]);
    assert!(shell.read_with(cx, |s, _| s.lib_open));
    click(cx, spots[3]);
    assert!(!shell.read_with(cx, |s, _| s.lib_open));
    click(cx, spots[4]);
    assert_eq!(route(cx), Route::Playlist("0".into()), "the library follows, without a Liked Songs button");
    click(cx, spots[0]);
    assert_eq!(route(cx), Route::Home);
    click(cx, spots[1]);
    assert_eq!(route(cx), Route::Search(String::new()));
    while asked.try_recv().is_ok() {}
    cx.simulate_input("moon");
    assert_eq!(route(cx), Route::Search("moon".into()));
    cx.executor().advance_clock(std::time::Duration::from_millis(400));
    cx.run_until_parked();
    let searched: Vec<String> = std::iter::from_fn(|| asked.try_recv().ok()).filter_map(|r| if let Request::Search(q) = r { Some(q) } else { None }).collect();
    assert_eq!(searched, ["moon"], "one search once the typing stops");
    cx.simulate_keystrokes("escape");
    assert_eq!(route(cx), Route::Search(String::new()), "Escape empties the field");
}

fn at_step(m: &mut super::Model, step: Step) {
    let i = Step::ALL.iter().position(|&s| s == step).unwrap();
    m.prefs = Default::default();
    m.setup.status = engine::setup::Status { account: i > 0, client_id: i > 1, key: i > 2, player: i > 2, ..Default::default() };
    m.setup.begin();
    m.playback.health = if i > 2 { Health::Running } else { Health::NoKey };
    m.playback.signed_in = Some(i > 3);
    m.playback.logged_in = Some(false);
}

fn setup_fits(cx: &mut TestAppContext, room: (f32, f32)) {
    cx.update(|cx| cx.set_reduce_motion(true));
    for with_code in [false, true] {
        for &step in Step::ALL {
            let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, room);
            shell.update(cx, |s, cx| {
                s.model.update(cx, |m, cx| {
                    at_step(m, step);
                    m.prefs.with_code = with_code;
                    cx.notify();
                })
            });
            redraw(cx);
            let stage = shell.read_with(cx, |s, cx| s.model.read(cx).stage());
            let what = format!("{stage:?} in {room:?}, with a code {with_code}");
            let (main, page) = (place(cx, "main").unwrap(), place(cx, "setup").expect("no setup page"));
            assert!(page.left() >= main.left() + px(11.) && page.right() <= main.right() - px(11.), "{what}: {page:?} in {main:?}");
            let sides = (page.left() - main.left(), main.right() - page.right());
            assert!((sides.0 - sides.1).abs() < px(2.), "{what}: the page is in the middle, {sides:?}");
            assert!(place(cx, "player").is_none(), "{what}: the player is in the way");
            for name in ["setup-go", "setup-back"] {
                let part = place(cx, name).unwrap_or_else(|| panic!("{what}: no {name}"));
                assert!(part.left() >= page.left() && part.right() <= page.right() && part.size.height >= px(44.), "{what}: {name} {part:?} in {page:?}");
            }
            assert!(place(cx, "setup-picture").is_none(), "{what}: pictures only for who asks");
            if place(cx, "setup-help").is_some() {
                shell.update(cx, |s, cx| s.model.update(cx, |m, cx| {
                    m.setup.help = true;
                    cx.notify();
                }));
                redraw(cx);
                let (page, picture) = (place(cx, "setup").unwrap(), place(cx, "setup-picture").expect("no picture"));
                assert!(picture.left() > page.left() && picture.right() < page.right(), "{what}: {picture:?} in {page:?}");
                assert!(picture.size.width > page.size.width * 0.7, "{what}: too small to read, {picture:?}");
            }
            cx.update(|window, _| window.remove_window());
            cx.run_until_parked();
        }
    }
}

#[gpui::test]
fn every_setup_step_fits_a_window(cx: &mut TestAppContext) {
    for room in [(1100., 640.), (1920., 1080.)] {
        setup_fits(cx, room);
    }
}

#[gpui::test]
fn every_setup_step_fits_a_phone(cx: &mut TestAppContext) {
    for room in [(320., 568.), (411., 891.)] {
        engine::PRETEND.set(Some(room));
        setup_fits(cx, room);
    }
}

#[gpui::test]
fn a_key_waits_until_it_can_be_saved(cx: &mut TestAppContext) {
    let (shell, asked, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
    let key = format!("spak_{}", "a1".repeat(16));
    let saved = || std::iter::from_fn(|| asked.try_recv().ok()).filter_map(|r| if let Request::SaveKey(k) = r { Some(k) } else { None }).collect::<Vec<_>>();
    let paste = |cx: &mut VisualTestContext, text: &str| {
        shell.update(cx, |s, cx| s.paste_key(text, cx));
        saved()
    };
    shell.update(cx, |s, cx| s.model.update(cx, |m, _| at_step(m, Step::Key)));
    assert!(paste(cx, "not a key").is_empty());
    assert!(paste(cx, &format!(" {key} ")).is_empty(), "the player is not there yet");
    let installed = |cx: &mut VisualTestContext| shell.update(cx, |s, cx| s.model.update(cx, |m, _| m.setup.status.player = true));
    shell.update(cx, |s, cx| s.model.update(cx, |m, _| m.setup.forget_waiting_key()));
    installed(cx);
    assert_eq!(paste(cx, &format!(" {key} ")), [key.as_str()]);
    assert!(paste(cx, &key).is_empty(), "one at a time");
    shell.update(cx, |s, cx| s.model.update(cx, |m, cx| m.handle(Msg::KeySaved(Ok(())), cx)));
    installed(cx);
    assert_eq!(paste(cx, &key), [key.as_str()], "a second key works like the first");
}

#[gpui::test]
fn allowing_access_ends_the_setup(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
    let step = |cx: &mut VisualTestContext| shell.read_with(cx, |s, cx| s.model.read(cx).open_step());
    let tell = |cx: &mut VisualTestContext, msg: Msg| shell.update(cx, |s, cx| s.model.update(cx, |m, cx| m.handle(msg, cx)));
    let login = |logged_in| Msg::Player(Update::Event(Event::AuthState { logged_in, is_active: false, device_name: String::new() }));
    tell(cx, login(false));
    tell(cx, Msg::Auth { signed_in: true, error: None });
    assert_eq!(step(cx), None, "someone who was signed in already is not sent back to the setup");
    shell.update(cx, |s, cx| s.model.update(cx, |m, _| at_step(m, Step::SignIn)));
    let sign_in = |cx: &mut VisualTestContext| shell.update(cx, |s, cx| s.model.update(cx, |m, _| m.setup.signing_in = true));
    sign_in(cx);
    tell(cx, Msg::Auth { signed_in: false, error: Some("Not on the list".into()) });
    assert_eq!(step(cx), Some(Step::SignIn), "a refused sign-in stays at its step");
    sign_in(cx);
    tell(cx, Msg::Auth { signed_in: true, error: None });
    redraw(cx);
    assert_eq!(step(cx), None);
    press("start-listening", cx);
    assert!(place(cx, "player").is_some() && place(cx, "home-song").is_some(), "the player connects by itself");
}

#[gpui::test]
fn a_friend_is_told_who_can_let_them_in(cx: &mut TestAppContext) {
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
    shell.update(cx, |s, cx| {
        s.model.update(cx, |m, cx| {
            for (with_code, friend) in [(true, true), (false, false)] {
                m.prefs.with_code = with_code;
                m.handle(Msg::Auth { signed_in: false, error: Some(engine::backend::NOT_ON_THE_LIST.into()) }, cx);
                assert_eq!(m.playback.auth_error.as_ref().unwrap().contains("friend"), friend);
            }
        })
    });
}

#[gpui::test]
fn deleting_everything_goes_back_to_the_start(cx: &mut TestAppContext) {
    let (shell, asked, cx) = open(cx, (Route::Settings, Tab::Account), true, true, (1280., 800.));
    shell.update(cx, |s, cx| {
        s.model.update(cx, |m, _| {
            m.prefs.client_id = Some("0123456789abcdef0123456789abcdef".into());
            m.prefs.keybinds.insert("PlayPause".into(), "Ctrl+Alt+P".into());
            m.prefs.eq[0] = 4.;
        });
        s.ask_forget(cx);
    });
    redraw(cx);
    while asked.try_recv().is_ok() {}
    assert!(shell.read_with(cx, |s, cx| s.model.read(cx).library.is_some()), "asking deletes nothing");
    shell.update(cx, |s, cx| s.forget_everything(cx));
    redraw(cx);
    assert!(std::iter::from_fn(|| asked.try_recv().ok()).any(|r| matches!(r, Request::ForgetEverything)));
    shell.read_with(cx, |s, cx| {
        let m = s.model.read(cx);
        assert_eq!(m.prefs, Default::default());
        assert!(m.library.is_none() && m.me.is_none() && m.home.is_none() && m.pages.is_empty() && m.playback.item.is_none());
        assert_eq!((m.open_step(), m.history.current()), (Some(Step::Account), &Route::Home));
    });
    assert!(place(cx, "welcome").is_some());
}

#[gpui::test]
fn the_start_screen_leads_to_your_files_or_to_spotify(cx: &mut TestAppContext) {
    let (shell, asked, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
    let fresh = |cx: &mut VisualTestContext| {
        shell.update(cx, |s, cx| {
            s.model.update(cx, |m, cx| {
                m.forget_everything();
                m.setup.status = Default::default();
                cx.notify();
            })
        });
        redraw(cx);
        while asked.try_recv().is_ok() {}
    };
    let tell = |cx: &mut VisualTestContext, msg: Msg| {
        shell.update(cx, |s, cx| s.model.update(cx, |m, cx| m.handle(msg, cx)));
        shell.update(cx, |s, cx| s.model.update(cx, |m, _| m.setup.status = Default::default()));
        redraw(cx);
    };
    let press = |cx: &mut VisualTestContext, name: &'static str| {
        let at = place(cx, name).unwrap_or_else(|| panic!("no {name}")).center();
        cx.simulate_click(at, Default::default());
        redraw(cx);
    };
    fresh(cx);
    assert!(place(cx, "welcome").is_some() && place(cx, "rail").is_none() && place(cx, "player").is_none());
    press(cx, "welcome-without");
    assert!(place(cx, "welcome").is_none() && place(cx, "menu").is_some() && place(cx, "player").is_some(), "new people start with Calm");
    assert!(place(cx, "home-place-1").is_some() && place(cx, "home-drift").is_none(), "their own files and a way to sign in");

    fresh(cx);
    press(cx, "welcome-code");
    assert!(place(cx, "setup").is_some());
    press(cx, "setup-back");
    assert!(place(cx, "welcome").is_some(), "back to the first screen");

    fresh(cx);
    press(cx, "welcome-sign-in");
    assert!(std::iter::from_fn(|| asked.try_recv().ok()).any(|r| matches!(r, Request::Meet)), "the browser opens at once");
    assert!(place(cx, "setup").is_some());
    tell(cx, Msg::Met(Ok(engine::jam::auth::Plan::Free)));
    assert!(place(cx, "setup").is_none(), "a free account does not get the tutorial");
    press(cx, "premium-without");
    assert!(place(cx, "home-place-0").is_some());
}

fn other<V: gpui::Render>(cx: &VisualTestContext) -> Vec<VisualTestContext> {
    let all = cx.windows();
    all.into_iter().filter(|w| w.downcast::<V>().is_some()).map(|w| VisualTestContext::from_window(w, cx)).collect()
}

fn tell(shell: &gpui::Entity<Shell>, say: Say, cx: &mut VisualTestContext) {
    shell.update(cx, |s, cx| {
        s.model.update(cx, |m, cx| {
            m.tell(say);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

fn away(shell: &gpui::Entity<Shell>, name: &str, cx: &mut VisualTestContext) {
    shell.update(cx, |s, cx| {
        s.model.update(cx, |m, _| {
            m.window_active = false;
            m.playback.volume = 50;
            m.playback.item = Some(Song { uri: "spotify:track:1".into(), decorations: Decorations { identity: Some(Identity { name: name.into() }), ..Default::default() }, ..Default::default() });
        })
    });
}

fn wait(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(std::time::Duration::from_millis(ms));
    cx.run_until_parked();
}

#[gpui::test]
fn a_new_song_pops_up_and_leaves(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
    away(&shell, LONG, cx);
    for style in [PopupStyle::Card, PopupStyle::Slim] {
        shell.update(cx, |s, cx| s.model.update(cx, |m, _| m.prefs.popup.style = style));
        tell(&shell, Say::Song, cx);
        let mut shown = other::<Popup>(cx);
        assert_eq!(shown.len(), 1, "{style:?}");
        let room = shown[0].update(|w, _| w.viewport_size());
        let card = shown[0].debug_bounds("popup").expect("no card");
        assert!(card.left() >= px(8.) && card.right() <= room.width - px(8.) && card.bottom() <= room.height, "{style:?}: {card:?} in {room:?}");
        if style == PopupStyle::Card {
            let buttons = shown[0].debug_bounds("popup-buttons").expect("no buttons");
            assert!(buttons.right() <= card.right() - px(8.) && buttons.size.width > px(60.), "{buttons:?} in {card:?}");
        }
        wait(cx, 4000);
        assert_eq!(other::<Popup>(cx).len(), 1, "{style:?} stays for five seconds");
        wait(cx, 1500);
        wait(cx, 500);
        assert!(other::<Popup>(cx).is_empty(), "{style:?} leaves by itself");
    }
}

#[gpui::test]
fn volume_and_like_keybinds_show_no_popup(cx: &mut TestAppContext) {
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
    away(&shell, LONG, cx);
    for act in [Act::Louder, Act::Mute, Act::Like] {
        shell.update(cx, |s, cx| s.act(act, cx));
        cx.run_until_parked();
        assert!(other::<Popup>(cx).is_empty(), "{act:?}");
    }
}

#[gpui::test]
fn a_cover_leaves_with_its_page(cx: &mut TestAppContext) {
    let (shell, _, cx) = open(cx, (Route::Playlist("1".into()), Tab::Look), false, false, (1280., 800.));
    let go = |cx: &mut VisualTestContext, route: Route| {
        shell.update(cx, |s, cx| s.go(route, cx));
        redraw(cx);
        shell.read_with(cx, |s, _| s.heroes.flies())
    };
    shell.update(cx, |s, cx| s.model.update(cx, |m, _| m.library = Some(Library::default())));
    redraw(cx);
    assert!(!go(cx, Route::Settings), "there is no place for it in the settings");
    assert!(!go(cx, Route::Playlist("2".into())), "nothing flies to a page that was not on screen");
}

#[gpui::test]
fn popups_stay_away_while_the_app_is_in_front(cx: &mut TestAppContext) {
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
    away(&shell, LONG, cx);
    shell.update(cx, |s, cx| s.model.update(cx, |m, _| m.window_active = true));
    tell(&shell, Say::Song, cx);
    assert!(other::<Popup>(cx).is_empty());
    for &place in Place::ALL {
        shell.update(cx, |s, cx| s.model.update(cx, |m, _| m.prefs.popup.place = place));
        tell(&shell, Say::Test, cx);
        assert_eq!(other::<Popup>(cx).len(), 1, "the test popup always shows, {place:?}");
    }
}

#[gpui::test]
fn every_mini_player_fits(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
    let set = |mini: Mini, text: u16, cx: &mut VisualTestContext| {
        shell.update(cx, |s, cx| {
            s.model.update(cx, |m, cx| {
                (m.prefs.mini, m.prefs.look.text_pct, m.prefs.overlay) = (mini, text, true);
                cx.notify();
            })
        });
        cx.run_until_parked();
    };
    for (&style, place) in MiniStyle::ALL.iter().flat_map(|s| [(s, Place::TopRight), (s, Place::LeftSide), (s, Place::BottomMiddle)]) {
        away(&shell, LONG, cx);
        for (size_pct, text) in [(70, 100), (100, 120), (140, 100)] {
            for (extras, stay_open) in [(false, true), (true, true), (true, false)] {
                let mini = Mini { style, place, size_pct, time: extras, volume: extras, like: extras, stay_open, ..Default::default() };
                let shape = style.shape(Some(place));
                let what = format!("{shape:?} {mini:?}, letters {text}");
                shell.update(cx, |s, cx| s.model.update(cx, |m, cx| {
                    m.prefs.overlay = false;
                    cx.notify();
                }));
                cx.run_until_parked();
                assert!(other::<Overlay>(cx).is_empty(), "{what}: closes");
                set(mini, text, cx);
                let mut open = other::<Overlay>(cx);
                assert_eq!(open.len(), 1, "{what}");
                redraw(&mut open[0]);
                let room = open[0].update(|w, _| w.viewport_size());
                let card = open[0].debug_bounds("mini").expect("no card");
                assert!(card.right() <= room.width + px(1.) && card.bottom() <= room.height + px(1.) && card.left() >= px(-1.) && card.top() >= px(-1.), "{what}: {card:?} in {room:?}");
                let folded = !stay_open && shape == MiniStyle::Dot;
                assert_eq!((card.size.height - room.height).abs() < px(1.5) && (card.size.width - room.width).abs() < px(1.5), !folded, "{what}: {card:?} in {room:?}");
                if stay_open {
                    let end = open[0].debug_bounds("mini-end").expect("no controls");
                    assert!(end.left() >= card.left() && end.right() <= card.right() - px(4.) && end.bottom() <= card.bottom() - px(4.), "{what}: {end:?} in {card:?}");
                }
                if stay_open && extras && shape != MiniStyle::Slim {
                    let seek = open[0].debug_bounds("mini-seek").expect("no time line");
                    assert!(seek.size.width > card.size.width * 0.5 && seek.bottom() <= card.bottom(), "{what}: {seek:?} in {card:?}");
                }
            }
        }
    }
}

#[gpui::test]
fn the_mini_player_follows_its_settings(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, _, cx) = open(cx, (Route::Settings, Tab::Mini), false, false, (1280., 800.));
    shell.update(cx, |s, cx| s.edit_prefs(cx, |p| p.overlay = true));
    redraw(cx);
    let at = |cx: &mut VisualTestContext| {
        redraw(cx);
        let mut open = other::<Overlay>(cx);
        assert_eq!(open.len(), 1);
        redraw(&mut open[0]);
        open[0].debug_bounds("mini").expect("no card").size
    };
    let wide = at(cx);
    // The places go around the screen, so one of them is at a side.
    let side = Place::ALL.iter().position(|&p| p == Place::LeftSide).unwrap();
    let name: &'static str = Box::leak(format!("mini-place-{side}").into_boxed_str());
    press(name, cx);
    assert_eq!(shell.read_with(cx, |s, cx| s.model.read(cx).prefs.mini.place), Place::LeftSide);
    let tall = at(cx);
    assert!(wide.width > wide.height && tall.height > tall.width, "{wide:?}, then {tall:?}");
}

#[gpui::test]
fn a_background_only_moves_when_asked_to(cx: &mut TestAppContext) {
    let (shell, _, cx) = open(cx, (Route::Settings, Tab::Look), false, false, (1280., 800.));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    let stage = cx.update(|w, _| w.root::<Stage>().flatten().expect("no stage"));
    let moves = |cx: &mut VisualTestContext| {
        redraw(cx);
        wait(cx, 1500);
        redraw(cx);
        stage.read_with(cx, |s, cx| s.sky.read(cx).is_moving())
    };
    assert!(!moves(cx));
    for (backdrop, moving, expected) in [(Backdrop::Stars, true, true), (Backdrop::Aurora, true, true), (Backdrop::Plain, true, false), (Backdrop::Aurora, false, false), (Backdrop::Gradient, true, true)] {
        shell.update(cx, |s, cx| s.edit_prefs(cx, |p| (p.look.backdrop, p.look.moving) = (backdrop, moving)));
        assert_eq!(moves(cx), expected, "{backdrop:?}, moving {moving}");
    }
    cx.deactivate_window();
    assert!(!moves(cx), "it rests while another app is in front");
}

#[gpui::test]
fn a_new_theme_changes_the_colours_of_the_app(cx: &mut TestAppContext) {
    let (shell, _, cx) = open(cx, (Route::Settings, Tab::Look), false, false, (1280., 800.));
    for &theme in Theme::ALL {
        shell.update(cx, |s, cx| s.edit_prefs(cx, |p| p.look.theme = theme));
        redraw(cx);
        let goal = super::theme::palette(theme);
        assert!(super::theme::now() == goal, "{theme:?}");
    }
}

fn own_list(shell: &gpui::Entity<Shell>, songs: Vec<Track>, cx: &mut VisualTestContext) {
    shell.update(cx, |s, cx| {
        s.model.update(cx, |m, cx| {
            let page = m.pages.get_mut(&Route::Playlist("1".into())).expect("no playlist");
            page.header.owner_id = Some("me".into());
            page.tracks = songs;
            page.complete = true;
            cx.notify();
        })
    });
    redraw(cx);
}

fn short(names: &[&str]) -> Vec<Track> {
    names.iter().map(|n| Track { uri: format!("spotify:track:{n}"), name: (*n).into(), duration_ms: 200_000, ..Default::default() }).collect()
}

fn listed(shell: &gpui::Entity<Shell>, cx: &mut VisualTestContext) -> String {
    shell.read_with(cx, |s, cx| s.model.read(cx).pages[&Route::Playlist("1".into())].tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(""))
}

fn picked(shell: &gpui::Entity<Shell>, cx: &mut VisualTestContext) -> String {
    shell.update(cx, |s, cx| s.picked(cx).iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(""))
}

fn changes(asked: &Asked) -> Vec<Request> {
    std::iter::from_fn(|| asked.try_recv().ok()).filter(|r| matches!(r, Request::RemoveFromPlaylist { .. } | Request::Unlike(_) | Request::AddToPlaylist { .. } | Request::PlayIn(_))).collect()
}

#[gpui::test]
fn several_songs_can_be_selected_and_removed(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_reduce_motion(true);
        super::shell::bind_keys(cx);
    });
    let (shell, asked, cx) = open(cx, (Route::Playlist("1".into()), Tab::Look), false, false, (1280., 800.));
    own_list(&shell, short(&["a", "b", "c", "d", "e", "f"]), cx);
    let songs = place(cx, "songs").expect("no songs");
    let click = |cx: &mut VisualTestContext, row: f32, keys: Modifiers| {
        cx.simulate_click(point(songs.left() + px(300.), songs.top() + px(28. + 56. * row)), keys);
        redraw(cx);
    };
    changes(&asked);
    let loaded = |cx: &mut VisualTestContext, all: bool| {
        shell.update(cx, |s, cx| s.model.update(cx, |m, _| m.pages.get_mut(&Route::Playlist("1".into())).unwrap().complete = all));
        shell.update(cx, |s, cx| s.can_remove(cx))
    };
    assert!(!loaded(cx, false), "copies that are not loaded yet could be lost");
    assert!(loaded(cx, true));
    click(cx, 1., Modifiers::control());
    assert_eq!(picked(&shell, cx), "b");
    click(cx, 3., Modifiers::shift());
    assert_eq!(picked(&shell, cx), "bcd");
    click(cx, 2., Modifiers::default());
    assert_eq!(picked(&shell, cx), "bd", "while selecting, a plain click adds or takes away");
    let bar = place(cx, "picks").expect("no bar for the selection");
    let (main, player) = (place(cx, "main").unwrap(), place(cx, "player").unwrap());
    assert!(bar.left() >= main.left() && bar.right() <= main.right() && bar.bottom() <= player.top(), "{bar:?}");
    assert!(changes(&asked).is_empty(), "nothing plays or changes while selecting");
    cx.simulate_keystrokes("delete");
    redraw(cx);
    assert_eq!(listed(&shell, cx), "abcdef", "it asks first");
    shell.update(cx, |s, cx| s.remove_picked(cx));
    redraw(cx);
    assert_eq!(listed(&shell, cx), "acef");
    assert!(place(cx, "picks").is_none());
    match changes(&asked).as_slice() {
        [Request::RemoveFromPlaylist { uris, back, .. }] => {
            assert_eq!(uris, &["spotify:track:b", "spotify:track:d"]);
            assert!(back.is_empty());
        }
        other => panic!("{} requests", other.len()),
    }
    cx.simulate_keystrokes("ctrl-a");
    assert_eq!(picked(&shell, cx), "acef");
    let filter = |cx: &mut VisualTestContext, text: &str| {
        shell.update(cx, |s, cx| {
            s.filter.update(cx, |f, cx| f.set_text(text, cx));
            cx.notify();
        });
        redraw(cx);
    };
    filter(cx, "e");
    assert_eq!(picked(&shell, cx), "e");
    shell.update(cx, |s, cx| s.remove_picked(cx));
    filter(cx, "");
    assert_eq!(listed(&shell, cx), "acf", "songs hidden by the filter stay");
    changes(&asked);
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_keystrokes("escape");
    assert_eq!(picked(&shell, cx), "");
    click(cx, 0., Modifiers::default());
    assert!(matches!(changes(&asked).as_slice(), [Request::PlayIn(_)]), "a plain click plays again");
}

#[gpui::test]
fn the_selection_bar_and_its_menu_fit_everywhere(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    for (room, library, side) in [((1100., 640.), true, true), ((1100., 640.), false, false), ((1280., 800.), true, true), ((1920., 1080.), true, true)] {
        let (shell, _, cx) = open(cx, (Route::Playlist("1".into()), Tab::Look), library, side, room);
        own_list(&shell, short(&["a", "b", "a", "c"]), cx);
        shell.update(cx, |s, cx| assert!(s.pick_everything(cx)));
        redraw(cx);
        let (bar, main) = (place(cx, "picks").expect("no bar"), place(cx, "main").unwrap());
        assert!(bar.left() >= main.left() && bar.right() <= main.right(), "{room:?} {library} {side}: {bar:?} in {main:?}");
        shell.update(cx, |s, cx| s.queue_picked(false, cx));
        redraw(cx);
        assert!(place(cx, "picks").is_none());
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

#[gpui::test]
fn duplicates_are_found_and_only_the_extra_copies_go(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, asked, cx) = open(cx, (Route::Playlist("1".into()), Tab::Look), false, false, (1280., 800.));
    own_list(&shell, short(&["a", "b", "c"]), cx);
    assert!(place(cx, "doubles").is_none(), "no button without duplicates");
    own_list(&shell, short(&["a", "b", "a", "c", "b", "a"]), cx);
    let button = place(cx, "doubles").expect("no duplicates button");
    changes(&asked);
    cx.simulate_click(button.center(), Modifiers::default());
    redraw(cx);
    assert_eq!(picked(&shell, cx), "aab", "the first copy of each is kept");
    shell.update(cx, |s, cx| s.remove_picked(cx));
    redraw(cx);
    assert_eq!(listed(&shell, cx), "abc");
    assert!(place(cx, "doubles").is_none());
    match changes(&asked).as_slice() {
        [Request::RemoveFromPlaylist { uris, back, .. }] => {
            assert_eq!(uris.len(), 2);
            assert_eq!(back, &[(0, "spotify:track:a".to_owned()), (1, "spotify:track:b".to_owned())]);
        }
        other => panic!("{} requests", other.len()),
    }
}

#[gpui::test]
fn selected_songs_go_to_the_queue_and_to_playlists(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, asked, cx) = open(cx, (Route::Playlist("1".into()), Tab::Look), false, false, (1280., 800.));
    own_list(&shell, short(&["a", "b", "c", "d"]), cx);
    let queue = |cx: &mut VisualTestContext| shell.read_with(cx, |s, cx| s.model.read(cx).held.items().iter().map(|h| h.name.clone()).collect::<String>());
    let pick = |rows: &[usize], cx: &mut VisualTestContext| {
        shell.update(cx, |s, cx| rows.iter().for_each(|&i| assert!(s.pick_click(i, Modifiers::control(), cx))));
        redraw(cx);
    };
    pick(&[0, 1], cx);
    shell.update(cx, |s, cx| s.queue_picked(false, cx));
    pick(&[3, 2], cx);
    shell.update(cx, |s, cx| s.queue_picked(true, cx));
    assert_eq!(queue(cx), "cdab", "play next goes first, in the order of the list");
    changes(&asked);
    let uris = ["spotify:track:a", "spotify:track:z", "spotify:track:z"].map(str::to_owned);
    shell.update(cx, |s, cx| s.model.update(cx, |m, cx| m.add_all("spotify:playlist:1", "Mine", &uris, cx)));
    assert!(matches!(changes(&asked).as_slice(), [Request::AddToPlaylist { uris, .. }] if uris == &["spotify:track:z"]), "only what is not in there yet");
}

#[gpui::test]
fn the_sleep_timer_fades_and_pauses(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
    let model = shell.read_with(cx, |s, _| s.model.clone());
    let state = |cx: &mut VisualTestContext| model.read_with(cx, |m, _| (m.playback.playing(), m.playback.volume));
    let start = |cx: &mut VisualTestContext| {
        model.update(cx, |m, cx| {
            m.playback.volume = 60;
            m.playback.set_playing(true, super::now_ms());
            m.sleep_in(std::time::Duration::from_secs(40), cx);
        })
    };
    let run = |cx: &mut VisualTestContext, secs: u64| (0..secs * 2).for_each(|_| wait(cx, 500));
    start(cx);
    run(cx, 15);
    assert_eq!(state(cx), (true, 60));
    run(cx, 15);
    let (playing, volume) = state(cx);
    assert!(playing && (20..40).contains(&volume), "{volume}");
    run(cx, 11);
    assert!(!state(cx).0, "paused");
    run(cx, 2);
    assert_eq!(state(cx), (false, 60), "the volume comes back once it is quiet");
    start(cx);
    run(cx, 30);
    assert!(state(cx).1 < 60);
    model.update(cx, |m, _| m.stay_awake());
    assert_eq!(state(cx), (true, 60), "turning it off brings the volume back");
    run(cx, 30);
    assert!(state(cx).0);
}

#[gpui::test]
fn the_sleep_card_opens_above_the_player(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    for (room, library, side) in [((1280., 800.), false, false), ((1100., 640.), true, false)] {
        let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), library, side, room);
        let bar = shell.read_with(cx, |s, _| s.bar.clone());
        bar.update(cx, |b, cx| {
            b.open = Some(super::player_bar::Open::Sleep);
            cx.notify();
        });
        redraw(cx);
        let (card, player) = (place(cx, "sleep-card").expect("no card"), place(cx, "player").unwrap());
        assert!(card.bottom() <= player.top() + px(20.) && card.top() >= px(0.) && card.right() <= px(room.0), "{card:?} over {player:?}");
    }
}

#[gpui::test]
fn the_sleep_timer_takes_a_time_of_your_own(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    for room in [None, Some((411., 891.)), Some((320., 568.))] {
        engine::PRETEND.set(room);
        let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, room.is_some(), room.unwrap_or((1280., 800.)));
        let (bar, model) = shell.read_with(cx, |s, _| (s.bar.clone(), s.model.clone()));
        bar.update(cx, |b, cx| b.show(Some(super::player_bar::Open::Sleep), cx));
        redraw(cx);
        let (card, more) = (place(cx, "sleep-card").expect("no card"), place(cx, "sleep-more").expect("no button"));
        assert!(more.right() <= card.right() && card.left() >= px(0.), "{more:?} in {card:?}");
        press("sleep-more", cx);
        assert_eq!(model.read_with(cx, |m, _| m.prefs.sleep_minutes), 135);
        assert!(place(cx, "sleep-card").is_some(), "the card stays open while the time changes");
        press("sleep-less", cx);
        press("sleep-less", cx);
        press("sleep-own", cx);
        let left = model.read_with(cx, |m, cx| m.sleep_left(cx.background_executor().now()));
        assert_eq!(left.as_deref(), Some("105 min"));
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

#[gpui::test]
fn a_phone_can_paste_its_client_id(cx: &mut TestAppContext) {
    const ID: &str = "0123456789abcdef0123456789abcdef";
    engine::PRETEND.set(Some((411., 891.)));
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (411., 891.));
    shell.update(cx, |s, cx| {
        s.model.update(cx, |m, cx| {
            at_step(m, Step::ClientId);
            cx.notify();
        })
    });
    redraw(cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("something else".into()));
    press("setup-paste Client ID", cx);
    assert!(place(cx, "setup-paste Client ID").is_some(), "that was no Client ID");
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(format!(" {ID}\n")));
    press("setup-paste Client ID", cx);
    assert!(place(cx, "setup-paste Client ID").is_none());
    press("setup-go", cx);
    assert_eq!(shell.read_with(cx, |s, cx| s.model.read(cx).prefs.client_id.clone()).as_deref(), Some(ID));
}

#[gpui::test]
fn a_phone_looks_for_its_music_again_when_the_person_comes_back(cx: &mut TestAppContext) {
    engine::PRETEND.set(Some((411., 891.)));
    let (shell, asked, cx) = open(cx, (Route::Home, Tab::Look), false, false, (411., 891.));
    let looks = |asked: &Asked| std::iter::from_fn(|| asked.try_recv().ok()).filter(|r| matches!(r, Request::FindFiles { first: false })).count();
    looks(&asked);
    let model = shell.read_with(cx, |s, _| s.model.clone());
    model.update(cx, |m, _| m.look_for_music());
    assert_eq!(looks(&asked), 0, "not unless it was turned on");
    model.update(cx, |m, _| {
        m.prefs.find_music = true;
        m.look_for_music();
    });
    assert_eq!(looks(&asked), 1);
}

#[gpui::test]
fn a_phone_has_settings_of_its_own(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    for room in [(320., 568.), (411., 891.), (800., 1280.), (891., 411.)] {
        engine::PRETEND.set(Some(room));
        let (shell, asked, cx) = open(cx, (Route::Settings, Tab::Computer), false, false, room);
        let space = engine::system::Storage { songs: 1_260_000_000, saved: 48_000_000 };
        shell.update(cx, |s, cx| s.model.update(cx, |m, cx| m.handle(Msg::Storage(space), cx)));
        redraw(cx);
        let main = place(cx, "main").expect("no main");
        for name in ["set-full", "set-lit", "set-calm", "set-find", "set-clear"] {
            let part = place(cx, name).unwrap_or_else(|| panic!("no {name} in {room:?}"));
            assert!(part.left() >= main.left() && part.right() <= main.right() - px(16.), "{name} {part:?} sticks out of {main:?}");
        }
        while asked.try_recv().is_ok() {}
        shell.update(cx, |s, cx| s.edit_prefs(cx, |p| p.save_battery = true));
        redraw(cx);
        assert!(cx.update(|_, cx| cx.reduce_motion()));
        shell.update(cx, |s, cx| s.open_settings(Tab::Playing, cx));
        redraw(cx);
        assert!(place(cx, "set-autoplay").is_some(), "playback settings are together");
        shell.update(cx, |s, cx| s.open_settings(Tab::Computer, cx));
        redraw(cx);
        assert!(place(cx, "set-autoplay").is_none(), "and only there");
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

#[gpui::test]
fn the_wheel_over_the_volume_changes_it(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
    let model = shell.read_with(cx, |s, _| s.model.clone());
    model.update(cx, |m, _| m.playback.volume = 50);
    let at = place(cx, "bar-volume").expect("no volume").center();
    let roll = |cx: &mut VisualTestContext, lines: f32| {
        cx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Lines(point(0., lines)), ..Default::default() });
        redraw(cx);
        model.read_with(cx, |m, _| m.playback.volume)
    };
    assert_eq!(roll(cx, 3.), 55);
    assert_eq!(roll(cx, -6.), 45);
    assert_eq!(roll(cx, -90.), 0);
}

#[gpui::test]
fn the_player_waits_until_the_setup_is_done(cx: &mut TestAppContext) {
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1280., 800.));
    assert!(place(cx, "player").is_some());
    shell.update(cx, |s, cx| {
        s.model.update(cx, |m, cx| {
            m.setup.status.client_id = false;
            cx.notify();
        })
    });
    redraw(cx);
    assert!(place(cx, "player").is_none());
}

fn hear(shell: &gpui::Entity<Shell>, msg: Msg, cx: &mut VisualTestContext) {
    shell.update(cx, |s, cx| s.model.update(cx, |m, cx| {
        m.handle(msg, cx);
        cx.notify();
    }));
    redraw(cx);
}

fn press(name: &'static str, cx: &mut VisualTestContext) {
    let at = place(cx, name).unwrap_or_else(|| panic!("no {name}")).center();
    cx.simulate_click(at, Modifiers::none());
    redraw(cx);
}

fn downloads(asked: &Asked) -> Vec<String> {
    std::iter::from_fn(|| asked.try_recv().ok()).filter_map(|r| if let Request::GetUpdate(f) = r { Some(f.version) } else { None }).collect()
}

fn restarts<T, E>(from: &mut (impl Future<Output = Result<T, E>> + Unpin)) -> bool {
    futures_util::FutureExt::now_or_never(from).is_some_and(|asked| asked.is_ok())
}

#[gpui::test]
fn the_update_button_downloads_and_restarts(cx: &mut TestAppContext) {
    let mut restarted = cx.expect_restart();
    let (shell, asked, cx) = open(cx, (Route::Home, Tab::Look), true, true, super::stage::LEAST);
    assert!(place(cx, "top-update").is_none());
    hear(&shell, Msg::UpdateChecked(Ok(Some(Found::sample("9.0.0")))), cx);
    let (button, overlay) = (place(cx, "top-update").unwrap(), place(cx, "top-overlay").unwrap());
    assert!(button.right() < overlay.left() && overlay.left() - button.right() < px(12.), "{button:?} {overlay:?}");
    assert_eq!(downloads(&asked), Vec::<String>::new());
    press("top-update", cx);
    assert_eq!(downloads(&asked), ["9.0.0"]);
    hear(&shell, Msg::UpdateProgress(1.), cx);
    let wide = place(cx, "top-update").unwrap();
    assert!(wide.right() < place(cx, "top-overlay").unwrap().left() && wide.size.width < px(70.), "{wide:?}");
    hear(&shell, Msg::UpdateInstalled(Err("No room on the disk".into())), cx);
    assert_eq!(shell.read_with(cx, |s, cx| s.model.read(cx).notice.clone()).as_deref(), Some("No room on the disk"));
    press("top-update", cx);
    assert_eq!(downloads(&asked), ["9.0.0"]);
    assert!(!restarts(&mut restarted));
    hear(&shell, Msg::UpdateInstalled(Ok(())), cx);
    assert!(restarts(&mut restarted));
}

#[gpui::test]
fn automatic_updates_wait_for_the_next_start(cx: &mut TestAppContext) {
    let mut restarted = cx.expect_restart();
    let (shell, asked, cx) = open(cx, (Route::Settings, Tab::Computer), false, false, (1200., 1400.));
    press("set-update", cx);
    assert!(std::iter::from_fn(|| asked.try_recv().ok()).any(|r| matches!(r, Request::CheckUpdate)));
    assert!(place(cx, "set-update").is_none(), "one check at a time");
    hear(&shell, Msg::UpdateChecked(Err("offline".into())), cx);
    press("set-update", cx);
    hear(&shell, Msg::UpdateChecked(Ok(Some(Found::sample("9.0.0")))), cx);
    assert_eq!(downloads(&asked), Vec::<String>::new(), "off until the user turns it on");
    shell.update(cx, |s, cx| s.edit_prefs(cx, |p| p.auto_update = true));
    assert_eq!(downloads(&asked), ["9.0.0"]);
    hear(&shell, Msg::UpdateInstalled(Ok(())), cx);
    hear(&shell, Msg::UpdateChecked(Ok(Some(Found::sample("9.0.1")))), cx);
    assert_eq!(downloads(&asked), Vec::<String>::new());
    assert!(!restarts(&mut restarted), "music keeps playing");
    press("top-update", cx);
    assert!(restarts(&mut restarted));
}

#[gpui::test]
fn scrolling_the_fonts_leaves_the_page_alone(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, _, cx) = open(cx, (Route::Settings, Tab::Look), false, false, (1280., 700.));
    let page = |cx: &mut VisualTestContext| f32::from(shell.read_with(cx, |s, _| s.main_scroll.offset().y));
    let roll = |cx: &mut VisualTestContext, at: gpui::Point<Pixels>, lines: f32| {
        cx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Lines(point(0., lines)), ..Default::default() });
        redraw(cx);
    };
    shell.update(cx, |s, cx| {
        s.look_page.open_fonts(200);
        cx.notify();
    });
    redraw(cx);
    let main = place(cx, "main").unwrap().center();
    while place(cx, "all-fonts").is_none_or(|list| list.bottom() > px(600.)) {
        let was = page(cx);
        roll(cx, main, -3.);
        assert!(page(cx) < was, "the page scrolls everywhere else");
    }
    let list = place(cx, "all-fonts").unwrap().center();
    let was = page(cx);
    let first = place(cx, "font-0").expect("no fonts").top();
    roll(cx, list, -4.);
    assert!(place(cx, "font-0").is_none_or(|font| font.top() < first), "the list scrolls");
    roll(cx, list, -400.);
    roll(cx, list, 400.);
    assert_eq!(page(cx), was);
}

#[gpui::test]
fn popup_settings_show_only_while_the_song_popup_is_on(cx: &mut TestAppContext) {
    let (shell, _, cx) = open(cx, (Route::Settings, Tab::Popups), false, false, (1280., 1000.));
    for song in [true, false] {
        shell.update(cx, |s, cx| s.edit_prefs(cx, |p| p.notify_track_change = song));
        redraw(cx);
        assert_eq!(place(cx, "popup-try").is_some(), song, "song popup {song}");
    }
}

#[gpui::test]
fn a_phone_shows_that_the_music_stopped(cx: &mut TestAppContext) {
    use engine::player::{Position, Status};
    engine::PRETEND.set(Some((411., 891.)));
    let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (411., 891.));
    let heard = |cx: &mut VisualTestContext| shell.read_with(cx, |s, cx| s.model.read(cx).heard());
    let tell = |cx: &mut VisualTestContext, r| shell.update(cx, |s, cx| s.model.update(cx, |m, cx| m.handle(Msg::Remote(r), cx)));
    let item = shell.read_with(cx, |s, cx| s.model.read(cx).front().cloned());
    let position = Position { position_ms: 30_000., timestamp_ms: super::now_ms(), speed: 1. };
    let playing = engine::web_api::player::Remote { device: "Galaxy".into(), status: Status::Playing, item, position, volume: None, options: Default::default(), upcoming: Vec::new() };
    shell.update(cx, |s, cx| s.model.update(cx, |m, _| m.playback.is_active = false));
    tell(cx, Some(playing));
    assert!(heard(cx).0);
    tell(cx, None);
    let (plays, at) = heard(cx);
    assert!(!plays && (29_000. ..40_000.).contains(&at), "it stopped where it was: {plays} {at}");
}

fn sent_feedback(asked: &Asked) -> Vec<String> {
    std::iter::from_fn(|| asked.try_recv().ok()).filter_map(|r| if let Request::Feedback(text) = r { Some(text) } else { None }).collect()
}

#[gpui::test]
fn the_feedback_button_sits_between_the_mini_player_and_the_window_buttons(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    for layout in Layout::ALL {
        let (shell, _, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1100., 720.));
        shell.update(cx, |s, cx| {
            s.model.update(cx, |m, _| m.prefs.look.layout = *layout);
            s.match_look(cx);
        });
        redraw(cx);
        let [mini, feedback, smaller] = ["top-overlay", "top-feedback", "win-min"].map(|name| place(cx, name).unwrap_or_else(|| panic!("{layout:?}: no {name}")));
        assert!(mini.right() <= feedback.left() && feedback.right() <= smaller.left(), "{layout:?}: {mini:?} {feedback:?} {smaller:?}");
        press("top-feedback", cx);
        let card = place(cx, "dialog-card").unwrap_or_else(|| panic!("{layout:?}: no box"));
        assert!(card.top() > px(0.) && card.bottom() < px(720.), "{layout:?}: {card:?}");
    }
}

#[gpui::test]
fn feedback_is_written_over_several_lines_and_sent_once_an_hour(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_reduce_motion(true);
        super::text_input::bind_keys(cx);
    });
    let (shell, asked, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1100., 720.));
    press("top-feedback", cx);
    press("d-send", cx);
    assert!(sent_feedback(&asked).is_empty(), "there is nothing to send yet");
    press("feedback-text", cx);
    cx.simulate_input("More moons");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("and owls");
    let text = |cx: &mut VisualTestContext| shell.read_with(cx, |s, cx| s.feedback.read(cx).text().to_owned());
    assert_eq!(text(cx), "More moons\nand owls");
    redraw(cx);
    cx.simulate_keystrokes("home");
    cx.simulate_input("big ");
    redraw(cx);
    cx.simulate_keystrokes("up home");
    cx.simulate_input("Hi. ");
    assert_eq!(text(cx), "Hi. More moons\nbig and owls", "the keys work row by row");

    shell.update(cx, |s, cx| s.close_dialog(cx));
    redraw(cx);
    press("top-feedback", cx);
    assert_eq!(text(cx), "Hi. More moons\nbig and owls", "closing the box keeps the text");
    press("d-send", cx);
    assert_eq!(sent_feedback(&asked), ["Hi. More moons\nbig and owls"]);
    assert!(place(cx, "feedback-text").is_none() && place(cx, "d-send").is_none(), "it is on its way");

    hear(&shell, Msg::FeedbackSent(Err(engine::feedback::Refused::Failed)), cx);
    assert!(place(cx, "feedback-refused").is_some());
    assert_eq!(text(cx), "Hi. More moons\nbig and owls", "nothing is lost");
    press("d-send", cx);
    assert_eq!(sent_feedback(&asked).len(), 1);
    hear(&shell, Msg::FeedbackSent(Ok(())), cx);
    assert!(place(cx, "feedback-thanks").is_some());
    let notice = shell.read_with(cx, |s, cx| s.model.read(cx).notice.clone());
    assert_eq!(notice, None, "the box says it already");

    shell.update(cx, |s, cx| s.close_dialog(cx));
    redraw(cx);
    press("top-feedback", cx);
    assert!(place(cx, "feedback-thanks").is_some() && place(cx, "d-send").is_none(), "an hour has to pass first");
    shell.update(cx, |s, cx| {
        s.close_dialog(cx);
        s.model.update(cx, |m, _| m.prefs.feedback_at -= 60. * 60. * 1000.);
    });
    redraw(cx);
    press("top-feedback", cx);
    assert!(place(cx, "d-send").is_some());
    assert_eq!(text(cx), "", "the old text is gone");
}

#[gpui::test]
fn someone_who_closed_the_feedback_hears_how_it_went(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (shell, asked, cx) = open(cx, (Route::Home, Tab::Look), false, false, (1100., 720.));
    press("top-feedback", cx);
    cx.simulate_input(&"a".repeat(engine::feedback::MOST_LETTERS + 50));
    redraw(cx);
    press("d-send", cx);
    assert_eq!(sent_feedback(&asked)[0].len(), engine::feedback::MOST_LETTERS);
    shell.update(cx, |s, cx| s.close_dialog(cx));
    hear(&shell, Msg::FeedbackSent(Ok(())), cx);
    let notice = shell.read_with(cx, |s, cx| s.model.read(cx).notice.clone());
    assert_eq!(notice.as_deref(), Some("Thanks! Your feedback is sent"));
}

#[gpui::test]
fn feedback_on_a_phone_opens_from_the_settings_and_stays_above_the_keyboard(cx: &mut TestAppContext) {
    const KEYS: f32 = 320.;
    cx.update(|cx| cx.set_reduce_motion(true));
    engine::PRETEND.set(Some((411., 891.)));
    let (_, _, cx) = open(cx, (Route::Settings, Tab::Computer), false, false, (411., 891.));
    assert!(place(cx, "top-feedback").is_none());
    press("set-feedback", cx);
    press("feedback-text", cx);
    super::room::KEYS.set(KEYS);
    redraw(cx);
    let (card, send) = (place(cx, "dialog-card").expect("no box"), place(cx, "d-send").expect("no button"));
    assert!(card.top() >= px(0.) && card.bottom() <= px(891. - KEYS), "{card:?}");
    assert!(send.bottom() <= card.bottom() && send.size.height >= px(44.), "{send:?} in {card:?}");
    super::room::KEYS.set(0.);
}
