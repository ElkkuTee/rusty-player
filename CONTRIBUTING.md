# Building and changing Rusty Player

## How to build it

You need [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools. Rustup asks if you want to install those.

```powershell
cd app
cargo test --release
cargo build --release
```

The app ends up in `app/target/release/rusty-player.exe`. The first build takes a while, around 6 to 10 minutes.

* Rustup gets the right Rust version by itself, it's set in `app/rust-toolchain.toml`
* Only Windows is tested. The Mac code from Rustify is still in there, but nobody has tried it in a while
* If `librespot-core` stops building after you update packages, run `cargo update -p vergen --precise 9.0.6`

## Before you run it

* Use your own Spotify developer app, and never commit a Client Secret or a token
* If you call Spotify too much it blocks your developer app for hours. Set `RUSTIFY_OFFLINE=1` when you only work on the looks. Playing music still works
* Set `RUSTIFY_DATA_ROOT` to an empty folder to test the first setup. Your real settings and logins aren't touched then
* `RUSTIFY_CLIENT_ID` uses another Client ID than the one saved in the app

## How the code is written

* Make it work first, then make it good, then fast, then clean
* Don't write the same thing twice. Check if there's already a helper for it
* Only comment what the code can't say itself
* Don't add code for things that can't happen
* If the logic isn't super simple, add a small test for it
* Use the helpers in `theme.rs` for colours, glow and shadows, so everything looks the same
* Buttons react right away. Change the screen first and put it back if Spotify says no
* Long names end in `...` and nothing sticks out of its box. `window_tests.rs` checks that

## How to release a new version

1. Raise `version` in `app/Cargo.toml` and run `cargo check`
2. Write what's new in `docs/release-notes.md`
3. Try the app on your own PC, because everyone gets the update
4. Commit it and push a tag with the same number:

   ```powershell
   git tag v1.2.1
   git push origin main v1.2.1
   ```

GitHub tests it, builds it and puts it on the releases page. The app only takes an update if the version is higher, the file is called `Rusty-Player.exe` and its SHA-256 matches the one on GitHub.

When you add a new setting to `Prefs`, give it a default. That way people keep their old settings when they update.

You can build the same file yourself with this:

```powershell
powershell -ExecutionPolicy Bypass -File packaging\share.ps1
```

## Commits

* Keep the title short, and say in the text what you tested and what you didn't
* If you save an answer from Spotify for a test, take out the names, ids and pictures first
* Don't commit `soloist/` or `target/`

## Where things are

| What | Where |
|---|---|
| Windows, pages and panels | `app/src/ui/` |
| Colours, backgrounds and animations | `theme.rs`, `sky.rs` and `motion.rs` in `app/src/ui/` |
| Settings | `app/src/store.rs`, `app/src/ui/settings.rs` |
| Keybinds | `app/src/keybinds.rs`, `app/src/ui/keybinds.rs` |
| Equalizer | `app/src/effects/`, `app/src/ui/equalizer.rs` |
| Lyrics | `app/src/lyrics.rs`, `app/src/ui/lyrics.rs` |
| Everything that talks to Spotify | `app/src/backend.rs`, `app/src/web_api/` |
| The player | `app/src/player/` |
| Queue and cache | `app/src/queue.rs`, `app/src/cache.rs` |
| Jams and similar songs | `app/src/jam/` |
| First setup | `app/src/setup.rs`, `app/src/ui/setup.rs` |
| Updates | `app/src/update.rs`, `app/src/ui/update.rs` |
| The file people download | `packaging/share.ps1`, `.github/workflows/build.yml` |
| Speed test | `tools/measure.ps1` |
