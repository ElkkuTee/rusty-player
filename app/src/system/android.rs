use std::path::PathBuf;

pub fn data_root() -> Option<PathBuf> {
    crate::android::files_dir()
}

pub fn set(_: bool) -> bool {
    false
}

pub fn screen_is_taken() -> bool {
    false
}

pub fn listening_ports(_: u32) -> Vec<u16> {
    Vec::new()
}
