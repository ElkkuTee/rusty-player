use std::sync::Once;

use keyring_core::Entry;

const SERVICE: &str = "rusty-player";
const OLD_SERVICE: &str = "rustify";
const TEST_SERVICE: &str = "rusty-player-test";
static INIT: Once = Once::new();

#[cfg(target_os = "windows")]
use windows_native_keyring_store::Store;
#[cfg(target_os = "windows")]
const STORE_NAME: &str = "Windows Credential Manager";

#[cfg(target_os = "macos")]
use apple_native_keyring_store::keychain::Store;
#[cfg(target_os = "macos")]
const STORE_NAME: &str = "The macOS Keychain";

#[cfg(target_os = "android")]
use android_native_keyring_store::Store;
#[cfg(target_os = "android")]
const STORE_NAME: &str = "The Android keystore";

fn entry_in(service: &str, name: &str) -> Option<Entry> {
    INIT.call_once(|| {
        if let Ok(store) = Store::new() {
            keyring_core::set_default_store(store);
        }
    });
    Entry::new(service, name).ok()
}

fn is_test() -> bool {
    cfg!(any(test, feature = "testing")) || crate::system::test_root().is_some()
}

fn entry(name: &str) -> Option<Entry> {
    entry_in(if is_test() { TEST_SERVICE } else { SERVICE }, name)
}

fn move_login(from: &str, to: &str, name: &str) {
    let (Some(old), Some(new)) = (entry_in(from, name), entry_in(to, name)) else { return };
    let Ok(value) = old.get_password() else { return };
    if new.get_password().is_ok() || new.set_password(&value).is_ok() {
        let _ = old.delete_credential();
    }
}

/// Versions up to 1.2.0 saved logins under the old name.
pub fn adopt_old_logins() {
    if is_test() {
        return;
    }
    for name in [crate::web_api::auth::REFRESH_SECRET, crate::jam::auth::KEY] {
        move_login(OLD_SERVICE, SERVICE, name);
    }
}

pub fn load(name: &str) -> Option<String> {
    entry(name)?.get_password().ok()
}

pub fn store(name: &str, value: &str) -> anyhow::Result<()> {
    let e = entry(name).ok_or_else(|| anyhow::anyhow!("{STORE_NAME} is not available"))?;
    e.set_password(value)?;
    Ok(())
}

pub fn delete(name: &str) {
    if let Some(e) = entry(name) {
        let _ = e.delete_credential();
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn old_logins_move_once_and_never_replace_newer_ones() {
        let (from, to) = ("rusty-player-test-old", "rusty-player-test-new");
        let name = format!("login-{}", std::process::id());
        let (old, new) = (entry_in(from, &name).unwrap(), entry_in(to, &name).unwrap());

        old.set_password("first").unwrap();
        move_login(from, to, &name);
        let moved = (new.get_password().ok(), old.get_password().is_err());

        old.set_password("stale").unwrap();
        move_login(from, to, &name);
        let kept = (new.get_password().ok(), old.get_password().is_err());

        let _ = (old.delete_credential(), new.delete_credential());
        assert_eq!(moved, (Some("first".into()), true));
        assert_eq!(kept, (Some("first".into()), true));
    }
}
