<div align="center">

<img src="app/assets/app-1024.png" width="112" alt="">

# Rusty Player

**A small, fast music player for Spotify, with a sky you choose behind it.**

[**Download for Windows**](https://github.com/ElkkuTee/rusty-player/releases/latest/download/Rusty-Player.exe)

</div>

One program written in Rust, with no browser inside. It needs Windows 10 or 11, Spotify Premium and your own free Spotify
developer app. The app guides you through that with pictures.

## Install

1. Download `Rusty-Player.exe` and put it in a folder of its own. There is no installer.
2. Open it. The file is not signed, so Windows may warn you the first time: click **More info**, then **Run anyway**.
3. Follow the steps in the app.

## Updates

The app looks for a new version when it starts and every six hours. A download button then shows at the top right, and one
click updates and restarts the app. **Settings > General** has **Check for updates** and **Update automatically**, which
is off until you turn it on. Settings and sign-ins stay through every update.

## What it does

- Songs, albums, playlists, Liked Songs and podcasts. When a list ends, similar songs follow.
- Search, artist and album pages, and a profile with your top artists and songs.
- Lyrics that follow the song, over the colours of its cover.
- Keybinds that work in every program: play or pause, next, previous, seek, volume, mute, like.
- Nine themes, one of which follows the song's cover, and backgrounds from stars to your own picture or GIF, still or
  moving. Fonts and text size too.
- A small popup for each new song, and a mini player in three styles that stays on top of other windows.
- A sleep timer behind the moon in the player.
- Select several songs with Ctrl or Shift and a click, play them next, sort by the day they were added, and find
  duplicates in your own playlists.
- A 10-band equalizer with your own saved sounds.
- Make and edit playlists, reorder the queue, move the music to a phone or a speaker, start and join Jams.
- A tray icon, and a window that opens where you left it.

## Set up

1. Create an app on the [Spotify dashboard](https://developer.spotify.com/dashboard) with the redirect URI
   `http://127.0.0.1:8989/login`.
2. Copy its Client ID into Rusty Player.
3. Add the name and email of your Spotify account under **User Management**.
4. Copy your player key from the [key page](https://developer.spotify.com/dashboard/soloist) and paste it in.
   Spotify's own player, Soloist, downloads by itself.
5. Sign in on Spotify's page. Spotify may ask you to agree twice.
6. Open the normal Spotify app with the same account once, click the devices icon and pick **Rusty Player**.

**Settings > Connection** changes the Client ID and the player key, and **Delete everything** removes them, both
sign-ins and all settings from the PC.

## Good to know

- **The player expires.** Each version of Soloist stops about 90 days after Spotify built it. An **Update player**
  button then appears.
- **Unofficial parts.** Playback and the library use Spotify's official player and Web API. Jam, autoplay of similar
  songs and signing the player in use Spotify services that are not documented for other apps, and can stop working.
- **Your data.** Sign-ins are kept in Windows Credential Manager. The app talks to Spotify, to GitHub to look for
  updates, and to [LRCLIB](https://lrclib.net) for lyrics, which gets a song's title, artist, album and length. There is
  no tracking.

## Build it yourself

See [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

[MIT](LICENSE). Rusty Player is based on [Rustify](https://github.com/fozenistaken/rustify) by fozenistaken and
yigitkokoglu. The Spotify logo and like icons in `app/assets/spotify` belong to Spotify and are not covered by the
licence. Soloist is Spotify's software under Spotify's own terms and is not part of this repository. This project is not
made, endorsed or supported by Spotify.
