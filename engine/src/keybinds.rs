use global_hotkey::hotkey::{Code, HotKey, Modifiers};

use crate::store::Prefs;

const ALT: &str = if cfg!(target_os = "macos") { "Option" } else { "Alt" };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    PlayPause,
    Next,
    Prev,
    Ahead,
    Back,
    Louder,
    Quieter,
    Mute,
    Like,
    Overlay,
}

impl Act {
    pub const ALL: [Act; 10] =
        [Act::PlayPause, Act::Next, Act::Prev, Act::Ahead, Act::Back, Act::Louder, Act::Quieter, Act::Mute, Act::Like, Act::Overlay];

    pub fn name(self) -> &'static str {
        match self {
            Act::PlayPause => "Play or pause",
            Act::Next => "Next song",
            Act::Prev => "Previous song",
            Act::Ahead => "Forward 5 seconds",
            Act::Back => "Back 5 seconds",
            Act::Louder => "Volume up",
            Act::Quieter => "Volume down",
            Act::Mute => "Mute",
            Act::Like => "Like the playing song",
            Act::Overlay => "Show or hide the overlay",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Act::PlayPause => "play",
            Act::Next => "next",
            Act::Prev => "prev",
            Act::Ahead => "hop-ahead",
            Act::Back => "hop-back",
            Act::Louder => "volume",
            Act::Quieter => "volume-low",
            Act::Mute => "volume-off",
            Act::Like => "like",
            Act::Overlay => "overlay",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Act::PlayPause => "play_pause",
            Act::Next => "next",
            Act::Prev => "previous",
            Act::Ahead => "forward",
            Act::Back => "back",
            Act::Louder => "volume_up",
            Act::Quieter => "volume_down",
            Act::Mute => "mute",
            Act::Like => "like",
            Act::Overlay => "overlay",
        }
    }

    fn repeats(self) -> bool {
        matches!(self, Act::Ahead | Act::Back | Act::Louder | Act::Quieter)
    }

    fn at_first(self) -> Option<HotKey> {
        (self == Act::Overlay).then(|| HotKey::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::KeyO))
    }
}

impl Prefs {
    pub fn keybind(&self, act: Act) -> Option<HotKey> {
        let key = match self.keybinds.get(act.id()) {
            Some(text) => text.parse().ok(),
            None => act.at_first(),
        }?;
        Some(HotKey::new_with_repeat(Some(key.mods), key.key, act.repeats()))
    }

    pub fn set_keybind(&mut self, act: Act, key: Option<HotKey>) {
        self.keybinds.insert(act.id().into(), key.map(HotKey::into_string).unwrap_or_default());
    }

    pub fn keybind_owner(&self, key: HotKey, but: Act) -> Option<Act> {
        Act::ALL.into_iter().find(|a| *a != but && self.keybind(*a) == Some(key))
    }
}

fn stands_alone(key: Code) -> bool {
    let name = key.to_string();
    let f_key = name.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
    f_key || name.starts_with("Numpad") || matches!(key, Code::Pause | Code::ScrollLock)
}

pub fn why_not(key: HotKey, types: Option<char>) -> Option<String> {
    let strong = Modifiers::CONTROL | Modifiers::ALT | Modifiers::META;
    if !key.mods.intersects(strong) && !stands_alone(key.key) {
        return Some("Add Ctrl, Alt or Win".into());
    }
    let copying = matches!(key.key, Code::KeyA | Code::KeyC | Code::KeyV | Code::KeyX | Code::KeyZ);
    let closing = key.key == Code::F4 && key.mods == Modifiers::ALT;
    if key.mods == Modifiers::CONTROL && copying || closing {
        return Some("Other apps need these keys".into());
    }
    types.filter(|_| key.mods.contains(Modifiers::CONTROL | Modifiers::ALT)).map(|c| format!("These keys type {c}"))
}

pub fn caps(key: HotKey) -> Vec<String> {
    let mods = [
        (Modifiers::CONTROL, "Ctrl"),
        (Modifiers::ALT, ALT),
        (Modifiers::SHIFT, "Shift"),
        (Modifiers::META, if cfg!(target_os = "macos") { "Cmd" } else { "Win" }),
    ];
    let mut caps: Vec<String> = mods.into_iter().filter(|(m, _)| key.mods.contains(*m)).map(|(_, name)| name.to_owned()).collect();
    caps.push(key_name(key.key));
    caps
}

fn key_name(key: Code) -> String {
    let name = key.to_string();
    let named = match key {
        Code::ArrowLeft => "←",
        Code::ArrowRight => "→",
        Code::ArrowUp => "↑",
        Code::ArrowDown => "↓",
        Code::PageUp => "Page Up",
        Code::PageDown => "Page Down",
        Code::ScrollLock => "Scroll Lock",
        Code::NumpadAdd => "Num +",
        Code::NumpadSubtract => "Num -",
        Code::NumpadMultiply => "Num *",
        Code::NumpadDivide => "Num /",
        Code::NumpadDecimal => "Num .",
        _ => "",
    };
    if !named.is_empty() {
        return named.to_owned();
    }
    if let Some(n) = name.strip_prefix("Numpad") {
        return format!("Num {n}");
    }
    if let Some(letter) = name.strip_prefix("Key").or_else(|| name.strip_prefix("Digit")) {
        return letter.to_owned();
    }
    printed(key).unwrap_or(name)
}

#[cfg(target_os = "windows")]
const KEYS: [(u16, Code); 43] = {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    [
        (VK_SPACE, Code::Space),
        (VK_BACK, Code::Backspace),
        (VK_RETURN, Code::Enter),
        (VK_TAB, Code::Tab),
        (VK_LEFT, Code::ArrowLeft),
        (VK_RIGHT, Code::ArrowRight),
        (VK_UP, Code::ArrowUp),
        (VK_DOWN, Code::ArrowDown),
        (VK_HOME, Code::Home),
        (VK_END, Code::End),
        (VK_PRIOR, Code::PageUp),
        (VK_NEXT, Code::PageDown),
        (VK_INSERT, Code::Insert),
        (VK_DELETE, Code::Delete),
        (VK_PAUSE, Code::Pause),
        (VK_SCROLL, Code::ScrollLock),
        (VK_OEM_PLUS, Code::Equal),
        (VK_OEM_COMMA, Code::Comma),
        (VK_OEM_MINUS, Code::Minus),
        (VK_OEM_PERIOD, Code::Period),
        (VK_OEM_1, Code::Semicolon),
        (VK_OEM_2, Code::Slash),
        (VK_OEM_3, Code::Backquote),
        (VK_OEM_4, Code::BracketLeft),
        (VK_OEM_5, Code::Backslash),
        (VK_OEM_6, Code::BracketRight),
        (VK_OEM_7, Code::Quote),
        (VK_OEM_102, Code::IntlBackslash),
        (VK_NUMPAD0, Code::Numpad0),
        (VK_NUMPAD1, Code::Numpad1),
        (VK_NUMPAD2, Code::Numpad2),
        (VK_NUMPAD3, Code::Numpad3),
        (VK_NUMPAD4, Code::Numpad4),
        (VK_NUMPAD5, Code::Numpad5),
        (VK_NUMPAD6, Code::Numpad6),
        (VK_NUMPAD7, Code::Numpad7),
        (VK_NUMPAD8, Code::Numpad8),
        (VK_NUMPAD9, Code::Numpad9),
        (VK_ADD, Code::NumpadAdd),
        (VK_SUBTRACT, Code::NumpadSubtract),
        (VK_MULTIPLY, Code::NumpadMultiply),
        (VK_DIVIDE, Code::NumpadDivide),
        (VK_DECIMAL, Code::NumpadDecimal),
    ]
};

#[cfg(target_os = "windows")]
fn code_of(vk: u16) -> Option<Code> {
    let named = |text: String| text.parse::<HotKey>().ok().map(|k| k.key);
    match vk {
        0x30..=0x39 | 0x41..=0x5a => named(char::from(vk as u8).to_string()),
        0x70..=0x87 => named(format!("F{}", vk - 0x6f)),
        _ => KEYS.iter().find(|(k, _)| *k == vk).map(|(_, code)| *code),
    }
}

#[cfg(target_os = "windows")]
fn vk_of(key: Code) -> Option<u16> {
    (8..255).find(|vk| code_of(*vk) == Some(key))
}

#[cfg(target_os = "windows")]
fn printed(key: Code) -> Option<String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MapVirtualKeyW};
    let shown = unsafe { MapVirtualKeyW(vk_of(key)?.into(), MAPVK_VK_TO_CHAR) } & 0xffff;
    char::from_u32(shown).filter(|c| !c.is_control() && !c.is_whitespace()).map(|c| c.to_uppercase().collect())
}

#[cfg(not(target_os = "windows"))]
fn printed(_: Code) -> Option<String> {
    None
}

#[cfg(target_os = "windows")]
pub fn typed(key: HotKey) -> Option<char> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC, MapVirtualKeyW, ToUnicode, VK_CONTROL, VK_MENU, VK_SHIFT};
    const LEAVE_THE_KEYBOARD_AS_IT_IS: u32 = 4;
    let vk = vk_of(key.key)?;
    let mut state = [0u8; 256];
    for (held, vk) in [(Modifiers::CONTROL, VK_CONTROL), (Modifiers::ALT, VK_MENU), (Modifiers::SHIFT, VK_SHIFT)] {
        state[usize::from(vk)] = if key.mods.contains(held) { 0x80 } else { 0 };
    }
    let mut out = [0u16; 8];
    let n = unsafe {
        let scan = MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC);
        ToUnicode(vk.into(), scan, state.as_ptr(), out.as_mut_ptr(), out.len() as i32, LEAVE_THE_KEYBOARD_AS_IT_IS)
    };
    let c = char::decode_utf16(out[..n.unsigned_abs().min(8) as usize].iter().copied()).next()?.ok()?;
    (!c.is_control() && c != ' ').then_some(c)
}

#[cfg(not(target_os = "windows"))]
pub fn typed(_: HotKey) -> Option<char> {
    None
}

/// The one key that is held right now, with its modifiers.
#[cfg(target_os = "windows")]
pub fn held() -> Option<HotKey> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT};
    let down = |vk: u16| unsafe { GetKeyState(vk.into()) } < 0;
    let mut mods = Modifiers::empty();
    mods.set(Modifiers::CONTROL, down(VK_CONTROL));
    mods.set(Modifiers::ALT, down(VK_MENU));
    mods.set(Modifiers::SHIFT, down(VK_SHIFT));
    mods.set(Modifiers::META, down(VK_LWIN) || down(VK_RWIN));
    let mut held = (8..255).filter(|vk| down(*vk)).filter_map(code_of);
    let key = held.next()?;
    held.next().is_none().then(|| HotKey::new(Some(mods), key))
}

/// A key the window system told about, by its name.
pub fn named(key: &str, [control, alt, shift, meta]: [bool; 4]) -> Option<HotKey> {
    let key = key.parse::<HotKey>().ok()?.key;
    let mut mods = Modifiers::empty();
    mods.set(Modifiers::CONTROL, control);
    mods.set(Modifiers::ALT, alt);
    mods.set(Modifiers::SHIFT, shift);
    mods.set(Modifiers::META, meta);
    Some(HotKey::new(Some(mods), key))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> HotKey {
        text.parse().unwrap()
    }

    #[test]
    fn a_keybind_is_kept_and_can_be_cleared() {
        let mut p = Prefs::default();
        assert_eq!(p.keybind(Act::PlayPause), None);
        assert_eq!(p.keybind(Act::Overlay), Some(key("alt+shift+KeyO")), "the overlay had this key before keybinds could be set");
        p.set_keybind(Act::PlayPause, Some(key("ctrl+alt+Space")));
        p.set_keybind(Act::Overlay, None);
        let p: Prefs = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(p.keybind(Act::PlayPause), Some(key("ctrl+alt+Space")));
        assert_eq!(p.keybind(Act::Overlay), None);
        assert_eq!(p.keybind_owner(key("ctrl+alt+Space"), Act::Next), Some(Act::PlayPause));
        assert_eq!(p.keybind_owner(key("ctrl+alt+Space"), Act::PlayPause), None);
    }

    #[test]
    fn only_volume_and_seeking_repeat_while_held() {
        let mut p = Prefs::default();
        for act in Act::ALL {
            p.set_keybind(act, Some(key("ctrl+F9")));
            assert_eq!(p.keybind(act).unwrap().repeat, act.repeats(), "{act:?}");
        }
        assert!(Act::Louder.repeats() && !Act::PlayPause.repeats());
    }

    #[test]
    fn keys_that_would_break_typing_are_refused() {
        for bad in ["KeyP", "shift+KeyP", "Space", "ArrowRight", "ctrl+KeyC", "alt+F4"] {
            assert!(why_not(key(bad), None).is_some(), "{bad}");
        }
        for good in ["F9", "Numpad5", "Pause", "ctrl+KeyP", "alt+shift+KeyO", "ctrl+alt+ArrowRight", "ctrl+shift+KeyC"] {
            assert_eq!(why_not(key(good), None), None, "{good}");
        }
        assert_eq!(why_not(key("ctrl+alt+Digit2"), Some('@')).as_deref(), Some("These keys type @"));
    }

    #[test]
    fn keybinds_read_like_the_keyboard() {
        assert_eq!(caps(key("shift+ctrl+alt+ArrowRight")), ["Ctrl", ALT, "Shift", "→"]);
        assert_eq!(caps(key("ctrl+KeyP")), ["Ctrl", "P"]);
        assert_eq!(caps(key("ctrl+Digit7")), ["Ctrl", "7"]);
        assert_eq!(caps(key("Numpad5")), ["Num 5"]);
        assert_eq!(caps(key("F13")), ["F13"]);
        assert_eq!(caps(key("ctrl+Space")), ["Ctrl", "Space"]);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn every_windows_key_is_saved_and_found_again() {
        let codes: Vec<(u16, Code)> = (8..255).filter_map(|vk| Some((vk, code_of(vk)?))).collect();
        assert_eq!(codes.len(), KEYS.len() + 26 + 10 + 24);
        for (vk, code) in codes {
            let saved = HotKey::new(Some(Modifiers::CONTROL), code);
            assert_eq!(saved.into_string().parse::<HotKey>().unwrap(), saved, "{vk:#x}");
            assert_eq!(vk_of(code), Some(vk));
            assert!(!caps(saved)[1].is_empty());
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "holds F24 in the whole of Windows for a moment and presses it once"]
    fn windows_tells_us_when_a_keybind_is_pressed() {
        use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{KEYEVENTF_KEYUP, VK_F24, keybd_event};
        use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};
        let manager = GlobalHotKeyManager::new().unwrap();
        let f24 = key("F24");
        manager.register(f24).unwrap();
        unsafe {
            keybd_event(VK_F24 as u8, 0, 0, 0);
            keybd_event(VK_F24 as u8, 0, KEYEVENTF_KEYUP, 0);
        }
        let since = std::time::Instant::now();
        let heard = loop {
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
                unsafe { DispatchMessageW(&msg) };
            }
            if let Ok(e) = GlobalHotKeyEvent::receiver().try_recv() {
                break Some(e);
            }
            if since.elapsed().as_secs() > 3 {
                break None;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        manager.unregister(f24).unwrap();
        assert_eq!(heard.map(|e| (e.id, e.state)), Some((f24.id(), HotKeyState::Pressed)));
    }
}
