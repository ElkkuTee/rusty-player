pub mod dsp;
#[cfg(any(test, target_os = "macos"))]
mod resample;
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "windows", path = "windows.rs")]
#[cfg_attr(target_os = "android", path = "android.rs")]
mod sound;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::thread::Thread;
use std::time::{Duration, Instant};

use dsp::{BANDS, BARS, Curve, Frame, Rack};

pub use sound::available;

const STOP_WAIT: Duration = Duration::from_millis(600);

struct Shared {
    curve: Mutex<Curve>,
    bars: Mutex<[f32; BARS]>,
    armed: AtomicBool,
    watched: AtomicBool,
    running: AtomicBool,
    deaf: AtomicBool,
    player: AtomicU32,
    worker: OnceLock<Thread>,
}

static SHARED: Shared = Shared {
    curve: Mutex::new([0.; BANDS.len()]),
    bars: Mutex::new([0.; BARS]),
    armed: AtomicBool::new(false),
    watched: AtomicBool::new(false),
    running: AtomicBool::new(false),
    deaf: AtomicBool::new(false),
    player: AtomicU32::new(0),
    worker: OnceLock::new(),
};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn wake() {
    SHARED.worker.get_or_init(sound::start).unpark();
}

#[cfg_attr(target_os = "android", allow(dead_code))]
fn mixed(rack: &mut Rack, sound: impl Iterator<Item = Frame>, level: f32, mut play: impl FnMut(Frame)) {
    let curve = *lock(&SHARED.curve);
    for x in sound {
        play(rack.run(x, &curve).map(|v| v * level));
    }
}

pub fn set(curve: Curve) {
    *lock(&SHARED.curve) = curve;
}

pub fn curve() -> Curve {
    *lock(&SHARED.curve)
}

/// Whether the dancing bars are on the screen. Nobody works them out otherwise.
pub fn watch(on: bool) {
    SHARED.watched.store(on, Ordering::Relaxed);
}

pub fn watched() -> bool {
    SHARED.watched.load(Ordering::Relaxed)
}

/// The bars of a sound this app plays itself.
pub fn show(bars: [f32; BARS]) {
    *lock(&SHARED.bars) = bars;
}

pub fn arm(on: bool) {
    if available() && SHARED.armed.swap(on, Ordering::Relaxed) != on {
        wake();
    }
}

pub fn bars() -> [f32; BARS] {
    *lock(&SHARED.bars)
}

pub fn player_started(pid: Option<u32>) {
    SHARED.player.store(pid.unwrap_or(0), Ordering::Relaxed);
    #[cfg(target_os = "windows")]
    if sound::left_quiet() {
        wake();
    }
}

pub fn deaf() -> bool {
    SHARED.deaf.load(Ordering::Relaxed)
}

pub fn stop() {
    arm(false);
    let since = Instant::now();
    while SHARED.running.load(Ordering::Acquire) && since.elapsed() < STOP_WAIT {
        std::thread::sleep(Duration::from_millis(5));
    }
}
