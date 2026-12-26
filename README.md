<div align="center">

<img src="app/assets/app-1024.png" width="112" alt="">

# Rusty Player

[**Download for Windows**](https://github.com/ElkkuTee/rusty-player/releases/latest/download/Rusty-Player.exe)

</div>

A Spotify player for Windows, written in Rust.

I made this because the normal Spotify app is laggy. It uses your own Spotify account, so you get the same music and the same library, just in a lighter app that you can make look how you want. It's mostly made for me and my friends, but anyone can use it.

## What you need

* Windows 10 or 11
* Spotify Premium
* Your own Spotify developer app. It's free and the app shows you how to make one with pictures

## What's in it

* The normal stuff: songs, albums, playlists, Liked Songs, podcasts, search, artist pages and your profile
* Lyrics that follow the song
* Keybinds that work everywhere, even when you're in another program
* Nine themes. One of them takes its colours from the song that's playing
* Backgrounds like stars, aurora and gradients, and they can be animated. You can also use your own picture or GIF
* Different fonts and text sizes
* A small popup when a new song starts
* A mini player that stays on top of other windows. It has three styles
* A sleep timer. It's the moon button in the player
* Playlist tools. Pick many songs at once, play them next, sort by date added and find duplicates
* A 10 band equalizer where you can save your own sounds
* Jams, and moving the music to your phone or a speaker
* Similar songs keep playing when your list ends

## How to install

1. Download `Rusty-Player.exe` and put it in its own folder. There's no installer, that one file is the whole app
2. Open it. Windows might warn you because the file isn't signed. Click **More info** and then **Run anyway**
3. Follow the steps in the app

## Updates

The app checks for a new version when you open it. If there is one, a download button shows up at the top right. Click it and the app updates and restarts.

You can also turn on automatic updates or check for one yourself in **Settings > General**. Your settings and logins stay when you update.

## Setting it up

The app walks you through all of this, but here it is if you get stuck.

1. Make an app on the [Spotify dashboard](https://developer.spotify.com/dashboard). Use `http://127.0.0.1:8989/login` as the redirect URI
2. Copy its Client ID into Rusty Player
3. Add your own Spotify name and email under **User Management**
4. Copy your player key from the [key page](https://developer.spotify.com/dashboard/soloist) and paste it in
5. Sign in with Spotify. It might ask you to agree twice
6. Open the normal Spotify app once, click the devices icon and pick **Rusty Player**. After that you don't need it open

## Good to know

* The music plays through Soloist, which is Spotify's own player. The app downloads it for you. Each version of it only works for about 90 days, then you get an **Update player** button
* Jams, similar songs and logging the player in use parts of Spotify that aren't really meant for other apps, so they could stop working one day
* Your logins are saved in Windows, not in a file. There's no tracking. The app only talks to Spotify, GitHub for updates and [LRCLIB](https://lrclib.net) for lyrics. LRCLIB only gets the name, artist, album and length of the song
* If you want to remove everything, use **Delete everything** in **Settings > Connection**. It logs you out and clears your keys and settings

Want to build it yourself or change something? Look at [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

[MIT](LICENSE), so you can do pretty much what you want with the code.

Rusty Player is based on [Rustify](https://github.com/fozenistaken/rustify) by fozenistaken and yigitkokoglu. The Spotify logo and like icons in `app/assets/spotify` belong to Spotify and aren't part of the licence. Soloist is Spotify's own software and isn't in this repo.

This isn't made or supported by Spotify.
