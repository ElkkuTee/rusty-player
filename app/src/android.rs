use std::borrow::Cow;
use std::fs::File;
use std::os::fd::AsRawFd as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use anyhow::{Context as _, Result};
use gpui_mobile::android::jni;

static FILES: OnceLock<PathBuf> = OnceLock::new();
const PLAYBACK: &str = "io.github.elkkutee.rustyplayer.Playback";
const PHONE: &str = "io.github.elkkutee.rustyplayer.Phone";
const SIGN_IN: &str = "io.github.elkkutee.rustyplayer.SignIn";
const WEB_PLAYER: &str = "io.github.elkkutee.rustyplayer.WebPlayer";

/// Calls something small in one of the app's own Java classes. A failure is only worth a line in the log.
macro_rules! tell_java {
    ($class:expr, $name:literal, $sig:literal, |$env:ident| $args:expr) => {
        tell_java!($class, $name, $sig, |$env| $args, |_v| Ok(()))
    };
    ($class:expr, $name:literal, $sig:literal, |$env:ident| $args:expr, |$value:ident| $answer:expr) => {
        jni::with_env(|$env| {
            let class = jni::find_app_class($env, $class)?;
            let args = $args;
            let $value = $env.call_static_method(&class, ::jni::jni_str!($name), ::jni::jni_sig!($sig), &args).map_err(|e| {
                $env.exception_clear();
                e.to_string()
            })?;
            $answer
        })
        .inspect_err(|e| log::warn!("{}: {e}", $name))
    };
}

#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("rusty-player"));
    jni::install_panic_hook();
    if let Some(dir) = app.internal_data_path() {
        let _ = FILES.set(dir);
    }
    let _ = crate::http::provider().install_default();
    jni::init_platform(&app);
    let Some(platform) = jni::shared_platform() else {
        log::error!("no platform");
        return;
    };
    let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::start(gpui::Application::with_platform(platform.into_rc()))));
    let _ = tell_java!(PLAYBACK, "quit", "()V", |_env| []);
    let _ = tell_java!(SIGN_IN, "quit", "()V", |_env| []);
    // Neither gpui nor its platform can start twice in one process, but Android would reuse it for the next opening.
    if ended.is_err() {
        std::process::abort();
    }
    std::process::exit(0);
}

/// Android ships one Roboto file, which gpui only draws in its regular weight, so the others come along.
/// Its emoji have been vector drawings since Android 13, which gpui can't draw, so pictures take their place.
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    let mut fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Roboto-Medium.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Roboto-SemiBold.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Roboto-Bold.ttf")),
    ];
    let pictures = |font: &[u8]| font.get(..1024).is_some_and(|start| start.windows(4).any(|tag| tag == b"CBDT"));
    let system = |name: &str| map(&File::open(Path::new("/system/fonts").join(name)).ok()?, 0, None);
    if !system("NotoColorEmoji.ttf").is_some_and(pictures) {
        fonts.extend(system("SamsungColorEmoji.ttf").filter(|f| pictures(f)).or_else(own_emoji).map(Cow::Borrowed));
    }
    fonts
}

fn own_emoji() -> Option<&'static [u8]> {
    let asset = jni::android_app()?.asset_manager().open(c"emoji.ttf")?;
    let at = asset.open_file_descriptor().ok()?;
    map(&File::from(at.fd), at.offset, Some(at.size))
}

/// Reads a part of a file only where it is used, for as long as the app runs.
fn map(file: &File, from: usize, size: Option<usize>) -> Option<&'static [u8]> {
    let size = size.or_else(|| usize::try_from(file.metadata().ok()?.len()).ok())?;
    let page = usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
    let skipped = from % page;
    let start = libc::off_t::try_from(from - skipped).ok()?;
    let at = unsafe { libc::mmap(std::ptr::null_mut(), size + skipped, libc::PROT_READ, libc::MAP_PRIVATE, file.as_raw_fd(), start) };
    (at != libc::MAP_FAILED).then(|| unsafe { std::slice::from_raw_parts(at.cast::<u8>().add(skipped), size) })
}

pub fn files_dir() -> Option<PathBuf> {
    FILES.get().cloned()
}

pub fn open_browser(url: &str) -> Result<()> {
    gpui_mobile::packages::url_launcher::launch_url(url).ok().context("could not open the browser")?;
    Ok(())
}

/// While one of these exists, Android leaves the app awake and online behind the browser.
pub struct Awake(());

pub fn stay_awake() -> Awake {
    use ::jni::objects::JValue;
    let _ = tell_java!(SIGN_IN, "start", "(Landroid/content/Context;)V", |env| [JValue::Object(&jni::activity(env)?)]);
    Awake(())
}

impl Drop for Awake {
    fn drop(&mut self) {
        let _ = tell_java!(SIGN_IN, "done", "()V", |_env| []);
    }
}

/// An address that opens this app from the browser. Android names a process after its app.
pub fn own_address() -> Option<String> {
    let name = std::fs::read_to_string("/proc/self/cmdline").ok()?;
    Some(format!("{}://open", name.split('\0').next()?))
}

/// Back with nothing left to close: the app steps aside and the music goes on.
pub fn leave() {
    let left = jni::with_env(|env| {
        let activity = jni::activity(env)?;
        env.call_method(&activity, ::jni::jni_str!("moveTaskToBack"), ::jni::jni_sig!("(Z)Z"), &[::jni::JValue::Bool(true)]).map_err(|e| {
            env.exception_clear();
            e.to_string()
        })?;
        Ok(())
    });
    if let Err(e) = left {
        log::warn!("back: {e}");
    }
}

/// Whether the screen stays on, and whether the bar at the top is hidden.
pub fn set_screen(lit: bool, full: bool) {
    use ::jni::objects::JValue;
    let _ = tell_java!(PHONE, "screen", "(Landroid/app/Activity;ZZ)V", |env| [JValue::Object(&jni::activity(env)?), JValue::Bool(lit), JValue::Bool(full)]);
}

/// How much of the window something covers, in the pixels of the screen.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Covered {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    /// From the bottom of the window to the top of the keyboard, also while it slides.
    pub keyboard: i32,
}

static COVERED: Mutex<Option<Covered>> = Mutex::new(None);
static UNCOVERED: OnceLock<async_channel::Sender<()>> = OnceLock::new();

/// gpui's own numbers don't know the keyboard and come late.
pub fn covered() -> Option<Covered> {
    *COVERED.lock().unwrap()
}

/// Hears each time `covered` changes.
pub fn cover_changes() -> async_channel::Receiver<()> {
    let (tell, hear) = async_channel::bounded(1);
    let _ = UNCOVERED.set(tell);
    hear
}

pub fn watch_covered() {
    use ::jni::objects::JValue;
    let _ = tell_java!(PHONE, "watch", "(Landroid/app/Activity;)V", |env| [JValue::Object(&jni::activity(env)?)]);
}

/// Called by Phone.java.
#[unsafe(no_mangle)]
extern "C" fn Java_io_github_elkkutee_rustyplayer_Phone_nativeCovered(_: *mut std::ffi::c_void, _: *mut std::ffi::c_void, left: i32, top: i32, right: i32, bottom: i32, keyboard: i32) {
    let now = Some(Covered { left, top, right, bottom, keyboard });
    if std::mem::replace(&mut *COVERED.lock().unwrap(), now) != now
        && let Some(tell) = UNCOVERED.get()
    {
        let _ = tell.try_send(());
    }
}

/// The short tick of a long press.
pub fn buzz() {
    use ::jni::objects::JValue;
    let _ = tell_java!(PHONE, "buzz", "(Landroid/app/Activity;)V", |env| [JValue::Object(&jni::activity(env)?)]);
}

pub fn may_read_music() -> bool {
    use ::jni::objects::JValue;
    tell_java!(PHONE, "mayRead", "(Landroid/content/Context;)Z", |env| [JValue::Object(&jni::activity(env)?)], |v| v.z().map_err(|e| e.to_string())).unwrap_or(false)
}

pub fn ask_for_music() {
    use ::jni::objects::JValue;
    let _ = tell_java!(PHONE, "ask", "(Landroid/app/Activity;)V", |env| [JValue::Object(&jni::activity(env)?)]);
}

/// The music on this phone, or nothing when the app may not look.
pub fn music_on_phone() -> Option<Vec<PathBuf>> {
    use ::jni::objects::JValue;
    if !may_read_music() {
        return None;
    }
    let songs = jni::with_env(|env| {
        let class = jni::find_app_class(env, PHONE)?;
        let context = jni::activity(env)?;
        let songs = env
            .call_static_method(&class, ::jni::jni_str!("songs"), ::jni::jni_sig!("(Landroid/content/Context;)Ljava/lang/String;"), &[JValue::Object(&context)])
            .and_then(|v| v.l())
            .map_err(|e| {
                env.exception_clear();
                e.to_string()
            })?;
        Ok(jni::get_string(env, &songs))
    });
    songs.inspect_err(|e| log::warn!("music on the phone: {e}")).ok().map(|s| s.lines().map(PathBuf::from).collect())
}

/// The song that is playing, for the lock screen and the notification.
pub struct Showing<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub cover: Option<PathBuf>,
    pub long_ms: u64,
    pub at_ms: u64,
    pub playing: bool,
    /// Whether the hidden web player plays it.
    pub web: bool,
}

type Pressed = Box<dyn Fn(crate::player::Command) + Send + Sync>;
static PRESSED: OnceLock<Pressed> = OnceLock::new();

/// `on` hears the buttons on the lock screen, in the notification and on headphones.
pub fn on_pressed(on: impl Fn(crate::player::Command) + Send + Sync + 'static) {
    let _ = PRESSED.set(Box::new(on));
}

pub fn show_playback(song: Option<Showing>) {
    use ::jni::objects::{JObject, JValue};
    let told = jni::with_env(|env| {
        let class = jni::find_app_class(env, PLAYBACK)?;
        let done = match &song {
            None => env.call_static_method(&class, ::jni::jni_str!("hide"), ::jni::jni_sig!("()V"), &[]),
            Some(s) => {
                let context = jni::activity(env)?;
                let title = env.new_string(s.title).map_err(|e| e.to_string())?;
                let artist = env.new_string(s.artist).map_err(|e| e.to_string())?;
                let cover: JObject = match &s.cover {
                    Some(path) => env.new_string(path.to_string_lossy()).map_err(|e| e.to_string())?.into(),
                    None => JObject::null(),
                };
                env.call_static_method(
                    &class,
                    ::jni::jni_str!("show"),
                    ::jni::jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;JJZZ)V"),
                    &[
                        JValue::Object(&context),
                        JValue::Object(&title),
                        JValue::Object(&artist),
                        JValue::Object(&cover),
                        JValue::Long(s.long_ms as i64),
                        JValue::Long(s.at_ms as i64),
                        JValue::Bool(s.playing),
                        JValue::Bool(s.web),
                    ],
                )
            }
        };
        done.map(drop).map_err(|e| {
            env.exception_clear();
            e.to_string()
        })
    });
    if let Err(e) = told {
        log::warn!("playback controls: {e}");
    }
}

/// Called by Playback.java, which has the same numbers.
#[unsafe(no_mangle)]
extern "C" fn Java_io_github_elkkutee_rustyplayer_Playback_nativeAction(_: *mut std::ffi::c_void, _: *mut std::ffi::c_void, what: i32, value: i64) {
    use crate::player::Command;
    let command = match what {
        0 => Command::Play { uri: None },
        1 => Command::Pause,
        2 => Command::SkipNext,
        3 => Command::SkipPrev,
        4 => Command::Seek { position_ms: value.max(0) as u64 },
        _ => return,
    };
    if crate::web_player::pressed(&command) {
        return;
    }
    if let Some(on) = PRESSED.get() {
        on(command);
    }
}

pub fn start_web_player(name: &str) {
    use ::jni::objects::JValue;
    let _ = tell_java!(WEB_PLAYER, "start", "(Landroid/content/Context;Ljava/lang/String;)V", |env| [
        JValue::Object(&jni::activity(env)?),
        JValue::Object(&env.new_string(name).map_err(|e| e.to_string())?.into())
    ]);
}

pub fn stop_web_player() {
    let _ = tell_java!(WEB_PLAYER, "stop", "()V", |_env| []);
}

pub fn web_player_token(token: &str) {
    use ::jni::objects::JValue;
    let _ = tell_java!(WEB_PLAYER, "token", "(Ljava/lang/String;)V", |env| [JValue::Object(&env.new_string(token).map_err(|e| e.to_string())?.into())]);
}

pub fn run_in_web_player(script: &str) {
    use ::jni::objects::JValue;
    let _ = tell_java!(WEB_PLAYER, "run", "(Ljava/lang/String;)V", |env| [JValue::Object(&env.new_string(script).map_err(|e| e.to_string())?.into())]);
}

/// Called by WebPlayer.java with what the hidden page says.
#[unsafe(no_mangle)]
extern "C" fn Java_io_github_elkkutee_rustyplayer_WebPlayer_nativeHeard(_: *mut std::ffi::c_void, _: *mut std::ffi::c_void, what: ::jni::sys::jobject, more: ::jni::sys::jobject) {
    let said = jni::with_env(|env| {
        // Java keeps both alive until this function ends.
        let (what, more) = unsafe { (::jni::objects::JObject::from_raw(env, what), ::jni::objects::JObject::from_raw(env, more)) };
        Ok((jni::get_string(env, &what), jni::get_string(env, &more)))
    });
    match said {
        Ok((what, more)) => crate::web_player::heard(what, more),
        Err(e) => log::warn!("web player: {e}"),
    }
}

/// Where a new version waits until Android installs it.
pub fn update_file() -> Result<PathBuf> {
    let dir = files_dir().context("no place for the update")?.join("update");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("Rusty-Player.apk"))
}

/// Android asks the person first, then closes this version and opens nothing by itself.
pub fn install_update() -> Result<()> {
    use ::jni::objects::JValue;
    let file = update_file()?;
    jni::with_env(|env| {
        let class = jni::find_app_class(env, "io.github.elkkutee.rustyplayer.Updater")?;
        let context = jni::activity(env)?;
        let path = env.new_string(file.to_string_lossy()).map_err(|e| e.to_string())?;
        env.call_static_method(
            &class,
            ::jni::jni_str!("install"),
            ::jni::jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[JValue::Object(&context), JValue::Object(&path)],
        )
        .map(drop)
        .map_err(|e| {
            env.exception_clear();
            e.to_string()
        })
    })
    .map_err(anyhow::Error::msg)
}
