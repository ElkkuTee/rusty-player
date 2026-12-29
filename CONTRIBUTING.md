# Working on Rusty Player

## Windows

Install [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools, then run these.

```powershell
cd app
cargo test
cargo run --release
```

The first build takes like 6 to 10 minutes. If `librespot-core` stops building after an update, run `cargo update -p vergen --precise 9.0.6`.

## Android

You need Java 17 or newer and Google's [command line tools](https://developer.android.com/studio#command-line-tools-only) in `~/Android/Sdk`. Then run these in Git Bash.

```bash
rustup target add aarch64-linux-android
sdkmanager "ndk;28.2.13676358" "platforms;android-36" "build-tools;36.0.0"
packaging/android.sh --fast
```

That makes `dist/Rusty-Player-debug.apk`, and you can have it on your phone at the same time as the real app. If you only want to know if the code compiles, use `--check`.

If you don't have a phone with you, set `RUSTY_PLAYER_PHONE=411x891` and use `cargo run`. It shows the phone version on your PC.

## Testing safely

* Set `RUSTY_PLAYER_DATA_ROOT` to an empty folder to start fresh. Your real settings and logins stay how they are.
* Add `RUSTY_PLAYER_REAL_LOGIN=1` to that if you want to test with your own Spotify login. Then don't press Start over, because it deletes the real one.
* Set `RUSTY_PLAYER_OFFLINE=1` when you don't need Spotify. If you call it too much it blocks your developer app for hours.
* Set `RUSTY_PLAYER_CLIENT_ID` if you want to use another Client ID than the saved one.

## How to write the code

* Make it work first, then make it good, then fast, then clean.
* Check if there's already a helper before you make a new one. Colours and shadows are in `theme.rs`.
* Only comment stuff the code can't say itself.
* If something is tricky, add a small test for it.
* Buttons should react right away. If Spotify says no, just put it back.
* Long names end in `...` and nothing sticks out of its box. `window_tests.rs` checks that.
* New settings in `Prefs` need a default so nobody loses their old ones.

## How to release

1. Raise `version` in `Cargo.toml` and run `cargo check`.
2. Write what's new in `docs/release-notes.md`.
3. Try it yourself first, because everyone gets the update.
4. Commit it and push a tag with the same number.

   ```powershell
   git tag v2.0.0
   git push origin main v2.0.0
   ```

GitHub then tests it, builds both apps and puts them on the same page. The app only updates if the version is higher and the SHA-256 matches the one on GitHub.

The Android app needs a signing key. Run `packaging/new-android-key.ps1` once and add the two secrets it tells you about on GitHub. Keep the file and the password safe, because without them nobody can update.

## Don't commit these

* Client Secrets, tokens or signing keys.
* `soloist/` or `target/`.
* Real names, ids or pictures if you save an answer from Spotify for a test.

## Where things are

| What | Where |
|---|---|
| Pages and panels | `app/src/ui/` |
| Layouts | `app/src/ui/layouts/`, one file each for the PC and the phone. A new one needs a line in `engine/src/look.rs` and in `layouts/mod.rs` |
| Settings | One line each in `app/src/ui/options.rs`. They are saved by `engine/src/store.rs` |
| Phone | In `app/src/ui/`: `hand.rs` says where the song and the buttons are in each layout, `phone.rs` draws them, `sheets.rs` has the panels that open from below, and `room.rs` and `touch.rs` handle the screen and fingers. Tablets use the PC layouts |
| Everything below has no windows and no colours | `engine/src/` |
| Spotify | `backend.rs`, `web_api/`, `player/` |
| Shuffle and the queue | `mix.rs`, `queue.rs` |
| Drift | `drift.rs` |
| Your own files | `files/` |
| Jams and similar songs | `jam/` |
| Equalizer | `effects/` |
| Updates | `update.rs` |
| Android only | `app/src/android.rs`, `android/` |
| Builds | `packaging/`, `.github/workflows/build.yml` |
