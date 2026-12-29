use std::path::PathBuf;

pub fn data_root() -> Option<PathBuf> {
    crate::phone::files_dir()
}

pub fn set(_: bool) -> bool {
    false
}

pub fn on_battery() -> bool {
    false
}

pub fn screen_is_taken() -> bool {
    false
}

pub fn listening_ports(_: u32) -> Vec<u16> {
    Vec::new()
}
