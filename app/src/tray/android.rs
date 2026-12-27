use gpui::{App, Window};

pub enum Action {
    #[expect(dead_code)]
    Show,
    #[expect(dead_code)]
    Quit,
}

pub fn listen(_: async_channel::Sender<Action>) {}

pub fn hide(_: &Window, _: &mut App) -> bool {
    false
}

pub fn show() {}
