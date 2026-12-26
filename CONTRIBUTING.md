# Contributing

## Build and test

```powershell
cd app
cargo test --release
cargo build --release
```

The program is `app/target/release/rusty-player.exe`. The first build takes 6 to 10 minutes on a Ryzen 5 5600X.

- You need [Rust](https://rustup.rs), and on Windows the Visual Studio C++ Build Tools, which rustup offers to install.
- The Rust version is pinned in `app/rust-toolchain.toml`; rustup installs it on the first build.
- Only Windows is built and tested. The macOS code that came with Rustify is still here, but nobody has tried it lately.
- `librespot-core` 0.8.0 needs `vergen` 9.0.6. If an update breaks its build: `cargo update -p vergen --precise 9.0.6`.

## Before you run it

- Use your own Spotify developer app. `RUSTIFY_CLIENT_ID` overrides the Client ID saved in the app. Never commit a Client Secret or a token.
- Spotify blocks a developer app for hours after too many Web API calls. For UI work run with `RUSTIFY_OFFLINE=1`
  (no Web API calls; cached data and playback still work). Every online launch costs a few calls.
- To see first-run setup or test it, set `RUSTIFY_DATA_ROOT` to an empty folder: settings, cache, player, player key and
  stored sign-ins then stay out of your real ones.
- Closing the app also closes the Soloist it started (a Job Object on Windows, a small shell watcher on macOS).

## Code rules

- Working first, then good, then fast, then clean.
- No repeated code: one shared helper, style token or component, used everywhere. Search before you write one.
- Comments only in config files; elsewhere names do the explaining. A comment says what code does now, never its
  history.
- No filler code, no wrapper that adds nothing, no check for a case that cannot happen.
- Non-trivial logic comes with a small test (`cargo test`). Write the failing test first.
- Night Sky look: the painted sky shows through panels made with `theme::liquid` and `theme::floating`. Use the helpers in
  `theme.rs` for colour, glow and shadow. Long names end in an ellipsis; `window_tests.rs` checks that nothing sticks out.
- Actions answer at once: change the UI first, let the server confirm or put it back with the reason.
- Motion uses transforms and springs; selection travels to the new item.

## Release

1. Raise `version` in `app/Cargo.toml`, run `cargo check`, and write `docs/release-notes.md`.
2. Commit to `main`, then push a tag with the same number:

   ```powershell
   git tag v1.2.0
   git push origin main v1.2.0
   ```

3. GitHub tests, builds and publishes it. Every copy of the app offers it at its next check, so try it on your own PC
   before you push the tag.

The app only takes an update whose tag is a higher version, whose file is called `Rusty-Player.exe`, and whose SHA-256
matches the one GitHub gives for it. Keep new settings in `Prefs` optional: `keep_known` drops only what it cannot read.

To build the same file on your own PC, run this from the repository root:

```powershell
powershell -ExecutionPolicy Bypass -File packaging\share.ps1
```

## Commits

- Short subject in the imperative ("Read the Client ID from RUSTIFY_CLIENT_ID"), body says why and what was checked,
  plainly what was not.
- Anonymise any captured Spotify JSON (names, ids, pictures) before committing it as a fixture.
- `soloist/` (Spotify's binary) and `target/` are never committed.

## Where things are

| Area | Files |
|---|---|
| Window, panels, pages | `app/src/ui/` (`shell.rs`, `side.rs`, `pages.rs`, `search.rs`, `library.rs`, `player_bar.rs`, `settings.rs`) |
| Colours, sky and motion | `app/src/ui/theme.rs`, `sky.rs`, `motion.rs` |
| Global keybinds | `app/src/keybinds.rs`, `app/src/ui/keybinds.rs` |
| Equalizer | `app/src/effects/`, `app/src/ui/equalizer.rs` |
| Lyrics | `app/src/lyrics.rs`, `app/src/ui/lyrics.rs` |
| Backend thread, requests and messages | `app/src/backend.rs` |
| Web API | `app/src/web_api/` |
| Soloist player | `app/src/player/` |
| Held queue (reorderable) | `app/src/queue.rs` |
| Disk cache | `app/src/cache.rs` |
| Jam and similar songs | `app/src/jam/` |
| First-run setup and its commands | `app/src/setup.rs`, `app/src/ui/setup.rs` |
| Updates | `app/src/update.rs`, `app/src/ui/update.rs` |
| The file people download | `packaging/share.ps1`, `.github/workflows/build.yml` |
| Speed and memory check | `tools/measure.ps1` |
