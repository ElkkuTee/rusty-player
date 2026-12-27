#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod backend;
mod cache;
mod effects;
#[expect(dead_code)]
mod jam;
mod keybinds;
mod look;
mod lyrics;
mod nav;
mod picks;
mod player;
mod queue;
mod secrets;
mod setup;
mod state;
mod start;
mod store;
mod system;
mod tint;
mod tray;
mod ui;
mod update;
mod web_api;

use gpui::{App, TitlebarOptions, WindowOptions, prelude::*, px, size};
use gpui_platform::application;

fn main() {
    system::adopt_old_data();
    secrets::adopt_old_logins();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = setup::run_cli(&args) {
        std::process::exit(code);
    }
    let backend = backend::start();
    application().with_assets(assets::Assets).run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if ui::overlay::is_all_that_is_open(cx) {
                cx.quit();
            }
        })
        .detach();
        ui::text_input::bind_keys(cx);
        ui::shell::bind_keys(cx);
        #[cfg(target_os = "macos")]
        app_menu(cx);
        let (bounds, display_id) = ui::stage::last_place(cx);
        let (tx, rx) = async_channel::unbounded();
        tray::listen(tx);
        cx.spawn(async move |cx| {
            while let Ok(action) = rx.recv().await {
                match action {
                    tray::Action::Show => {
                        tray::show();
                        #[cfg(target_os = "macos")]
                        cx.update(|cx| cx.activate(true));
                    }
                    tray::Action::Quit => {
                        tray::show();
                        cx.update(|cx| cx.quit());
                    }
                }
            }
        })
        .detach();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                display_id,
                titlebar: Some(TitlebarOptions {
                    title: Some("Rusty Player".into()),
                    appears_transparent: true,
                    traffic_light_position: cfg!(target_os = "macos").then(|| gpui::point(px(16.), px(21.))),
                }),
                window_min_size: Some(size(px(ui::stage::LEAST.0), px(ui::stage::LEAST.1))),
                app_owns_titlebar_drag: cfg!(target_os = "macos"),
                ..Default::default()
            },
            |window, cx| {
                cx.new(|cx| ui::stage::Stage::new(backend, window, cx))
            },
        )
        .detach();
        cx.activate(true);
    });
}

#[cfg(target_os = "macos")]
fn app_menu(cx: &mut App) {
    gpui::actions!(app, [Quit]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.bind_keys([gpui::KeyBinding::new("cmd-q", Quit, None)]);
    cx.set_menus([gpui::Menu::new("Rusty Player").items([gpui::MenuItem::action("Quit Rusty Player", Quit)])]);
}
