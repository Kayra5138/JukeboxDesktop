# Jukebox Desktop

A music player for your computer that plays the files already on it, and the
other half of [Jukebox](https://github.com/Kayra5138/JukeboxAndroid), my music
player for Android.

<p align="center">
  <img src="docs/screenshots/library.jpg" width="100%" alt="The library's albums as a wall of covers, the song playing and what is up next beside it">
</p>

I wanted the same player on my desk as in my pocket: the same library, the same
themes, the same lists, and one listening history between them. So I made it.
It works on its own too; you do not need the phone app.

No account, no server, no ads, no tracking. Your library, your history and your
stats stay on your computer. It is free software (GPL-3.0-or-later).

<p align="center">
  <img src="docs/screenshots/player.jpg" width="49%" alt="The whole window as the player, coloured by the cover, the lyrics beside it">
  <img src="docs/screenshots/rack.jpg" width="49%" alt="Albums as a rack of records, the one in front with its songs under it">
</p>

## Install

Download the file for your system from the
[latest release](https://github.com/Kayra5138/JukeboxDesktop/releases/latest):

| System | File | State |
|---|---|---|
| Linux | `.AppImage`, or `.deb` for Debian and Ubuntu | What I use every day |
| Windows | `-setup.exe` | Opened by a friend, **little tested** |
| macOS (Apple Silicon) | `.dmg` | Opened by a friend, **little tested** |

I only have a Linux computer, so what I know of the Windows and macOS versions
is what friends tell me. If you try one, please
[tell me how it went](https://github.com/Kayra5138/JukeboxDesktop/issues), even
if everything worked. I will update this table as I hear.

**Linux.** Make the AppImage runnable, then open it:

```sh
chmod +x jukebox-desktop*.AppImage
```

**Windows.** The installer is not signed, so Windows may say it protected your
PC. *More info → Run anyway* installs it.

**macOS.** The app is not signed with an Apple certificate, so macOS refuses to
open it the first time. Try to open it once, then go to *System Settings →
Privacy & Security* and press *Open Anyway*.

## Getting started

Jukebox plays everything under one folder, `Music/Jukebox` in your home folder
to begin with. Put your music there, or choose another folder in Settings.

If you have Jukebox on your phone (0.43.0 or newer), pair the two:

1. On the computer, open *Settings → Sync → Pair a phone*. It shows a QR code
   and a code you can type.
2. On the phone, open *Settings → Sync* and scan it.

Both have to be on the same home network. If the phone cannot connect, a
firewall is probably in the way; the same page on the computer says what to do
about it.

## What it does

### Your music

- Tracks, albums, artists and folders, as lists or as walls of covers.
- Albums as a rack of records to flip through, and your artists as a map.
- Your own lists, smart lists, and lists made from what you listen to.
- Details, covers and lyrics looked up, and written into the files if you want.
- Copies of the same song found, so that you can keep one.
- Songs trimmed: a long intro or a silent end left out, the two ends chosen by
  ear. The file itself is never changed.

<p align="center">
  <img src="docs/screenshots/artist-map.jpg" width="70%" alt="The artists of the library as a map, those alike near each other">
</p>

### Listening

- Crossfade from one song into the next, an equalizer, effects and volume
  levelling.
- Lyrics that follow the song, with translation done on your computer.
- Something moving with the music, if you like: a spectrum, ripples, sparks and
  more.
- Podcasts and audiobooks as tapes, each carried on from where you left it.
- A mini window, media keys, the system tray, and shortcuts for nearly
  everything (press `?` to see them).

<p align="center">
  <img src="docs/screenshots/music.webp" width="56%" alt="A spectrum moving with the music around the record">
  <img src="docs/screenshots/mini.jpg" width="30%" alt="The mini window">
</p>

### With your phone

- Listens, lists, favorites, edits, trims and settings kept in step, directly
  between the two over your home network, encrypted.
- Songs brought over from the phone, new ones by themselves if you like.
- Carry on here what the phone is playing, or the other way round.
- Play on both at the same moment.

### Finding music, and looking back

- Discover finds songs you do not have yet, close to what you play, and says why
  each one is there.
- Search YouTube and save the audio to your library.
- Stats, and a recap with cards to save.

<p align="center">
  <img src="docs/screenshots/discover.jpg" width="32%" alt="Discover: songs not in the library, each with the reason it is there">
  <img src="docs/screenshots/stats.jpg" width="32%" alt="Stats for the year">
  <img src="docs/screenshots/recap.jpg" width="32%" alt="A recap card: the most played artists of the year">
</p>

### Themes and languages

Over thirty themes, many of them glass. Jukebox speaks ten languages, too: English,
Turkish, German, Spanish, French, Italian, Brazilian Portuguese, Russian,
Japanese and Simplified Chinese.

<p align="center">
  <img src="docs/screenshots/themes.jpg" width="100%" alt="The same page in six of the themes">
</p>

Yes, one of them rains.

<p align="center">
  <img src="docs/screenshots/rain.webp" width="70%" alt="Rain running down the window over the list of songs">
</p>

## What goes over the network

Jukebox asks other services only for what a feature needs: MusicBrainz, the
Cover Art Archive and Apple for details and covers, LRCLIB for lyrics,
ListenBrainz, Apple and Deezer for Discover, Mozilla for translation models, and
YouTube, the Internet Archive and podcast feeds for what you search for or
follow there. Nothing is sent to me; I have no server to send it to.

Downloading from YouTube may go against its terms, and what you may keep depends
on where you live. That part is up to you.

## If something goes wrong

Open an [issue](https://github.com/Kayra5138/JukeboxDesktop/issues) and tell me
your system, what you did and what happened. This is an early version, so there
will be things to find.

## Building it yourself

You need Rust. After cloning:

```sh
scripts/vendor-slint.sh
cargo run --release
```

The rest is in [docs/BUILDING.md](docs/BUILDING.md).

## Licence

Copyright (C) 2026 Kayra5138. **GPL-3.0-or-later**, see [LICENSE](LICENSE). If
you get the app you get the source, and whatever is built on it stays open.

Slint draws the window and LAME makes the MP3s. Everyone else's work in Jukebox,
the photographs behind the themes included, is in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), and the licences of the
libraries in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt).
