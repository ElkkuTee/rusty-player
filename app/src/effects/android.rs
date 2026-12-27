use std::thread::Thread;

/// Android plays no sound of other apps back to us, so there is nothing to shape or draw here.
pub fn available() -> bool {
    false
}

pub fn start() -> Thread {
    std::thread::current()
}
