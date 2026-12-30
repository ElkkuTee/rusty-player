<div align="center">

<img src="app/assets/app-1024.png" width="112" alt="">

# Rusty Player

[**Windows**](https://github.com/ElkkuTee/rusty-player/releases/latest/download/Rusty-Player.exe) · [**Android**](https://github.com/ElkkuTee/rusty-player/releases/latest/download/Rusty-Player.apk)

</div>

A music player for Spotify and your own files, made with Rust.

I made this because the normal Spotify app is laggy. It's mostly for me and my friends but anyone can use it.

## What you need

* Windows 10 or 11, or Android 8 and up.
* Spotify Premium and a free developer app if you want to use Spotify. The app shows you how to make one.

If you don't have Spotify you can just continue without signing in and play your own files.

## What's in it

* Your Spotify library, search, lyrics, podcasts, Jams and etc.
* Five layouts: Calm, Library, Stage, Liquid glass and Tiles.
* A shuffle that goes through your whole list.
* Drift, which plays a few songs of one genre and then moves on to the next one.
* Your own music files like MP3, FLAC, M4A, OGG and WAV. These work offline too.
* Eight themes and moving backgrounds, and you can use your own pictures and fonts.
* An equalizer, a sleep timer and tools for your playlists.
* A mini player and keybinds that work everywhere, but only on Windows.
* On Android it can find the music on your phone, and there's a battery saver and full screen too.

## How to install

**Windows:** Put `Rusty-Player.exe` in its own folder and open it. If Windows warns you, click **More info** and then **Run anyway**. It only does that because the file isn't signed yet.

**Android:** Open `Rusty-Player.apk` on your phone, let your browser install apps and click **Install**.

You only need to do this once because the app tells you when there's a new version.

## How to remove it

**Windows:** Click **Delete everything** in **Settings > Account** and close the app. Then delete `Rusty-Player.exe` and the folder `%LOCALAPPDATA%\Rusty Player`.

**Android:** Uninstall it like any other app.

## Good to know

* On Windows the Spotify songs play through Soloist, which is Spotify's own player. The app downloads it for you and it needs an update about every 90 days.
* On Android they play through Spotify's own web player, which runs hidden inside the app. You don't need the normal Spotify app.
* You can't download Spotify songs for offline here, because Spotify only allows that in their own app.
* Jams and similar songs use parts of Spotify that aren't really made for other apps, so they might stop working one day.
* There's no tracking. The app only talks to Spotify, GitHub for updates, LRCLIB for lyrics and my feedback inbox if you send me something. You can read more in [Privacy](docs/privacy.md).

## Code signing policy

The Windows app isn't signed yet. This is how it works if SignPath accepts the project.

* Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).
* Committers, reviewers and approvers: [ElkkuTee](https://github.com/ElkkuTee).
* Only the file that GitHub builds from this repo gets signed, and I approve every release myself.
* [Privacy](docs/privacy.md)

## Credits and licence

It's open source with the [MIT](LICENSE) licence, so you can do pretty much whatever you want with the code. If you want to change something, look at [CONTRIBUTING.md](CONTRIBUTING.md).

* It's based on [Rustify](https://github.com/fozenistaken/rustify) by fozenistaken and yigitkokoglu.
* The Spotify logo and like icons in `app/assets/spotify` belong to Spotify, so they aren't part of the licence. Soloist is Spotify's too and it isn't in this repo.
* The Roboto fonts in `app/assets/fonts` use the [Open Font License](app/assets/fonts/OFL.txt).

This isn't made or supported by Spotify.
