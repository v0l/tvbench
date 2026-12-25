# tvbench

An ad free media centre. One home screen for your own films, shows, live TV and radio, with no ads, no account and no tracking.

[![licence: MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![ci](https://github.com/v0l/tvbench/actions/workflows/ci.yml/badge.svg)](https://github.com/v0l/tvbench/actions/workflows/ci.yml)

![Home screen with a hero and a continue watching row](docs/media/readme/home.webp)

tvbench is one app for every screen: Linux desktops, TV boxes such as a Raspberry Pi 5, Android and Android TV, and LG TVs. It is one Rust program that draws every frame on the GPU, so it stays quick on small hardware, and it is driven with a remote, a keyboard, a mouse or touch.

## Sources

You add the places your media lives, and tvbench merges them into one library and one search:

- Jellyfin and Emby servers
- folders of files, and DLNA servers on your network
- TV tuners: SAT>IP, HDHomeRun and local DVB, with a programme guide
- IPTV playlists you supply
- internet radio
- live streams on Nostr

Nothing is built in: no playlists, no portals, no torrent or debrid sources.

## What you get

**Details and playback.** Artwork, summary, resume, seasons and episodes. "Playback options" shows how this device will play the file and why: the decoder, the audio route, and every option that was refused with the reason.

![Details of a film with its buttons](docs/media/readme/details.webp)

**Player.** Audio tracks, subtitles, chapters, speed and a scrub bar. Dolby Digital, Dolby Digital Plus with Atmos and DTS are passed to your receiver untouched where the output takes them.

![Player with its control bar over a film](docs/media/readme/player.webp)

**Live TV.** A guide grid, channel groups, favourites and number entry.

![Live guide read from a satellite tuner](docs/media/readme/live.webp)

**Search.** An on screen keyboard made for a remote, with results as you type.

![Search with results](docs/media/readme/search.webp)

**Library.** Films and shows from every source in one grid, with resolution and HDR badges.

![Film grid](docs/media/readme/movies.webp)

## Install

**Debian and Ubuntu** (amd64 and arm64, including Raspberry Pi OS):

```
curl -fsSL https://apt.v0l.io/key.gpg | sudo tee /etc/apt/keyrings/v0l.gpg >/dev/null
printf 'Types: deb\nURIs: https://apt.v0l.io\nSuites: stable\nComponents: main\nSigned-By: /etc/apt/keyrings/v0l.gpg\n' | sudo tee /etc/apt/sources.list.d/v0l.sources
sudo apt update && sudo apt install tvbench
```

**Arch Linux.** `tvbench-bin` from the AUR.

**Android and Android TV (experimental).** Install `tvbench-<version>-android-universal.apk` from the latest release; it covers 64 and 32 bit ARM devices. `scripts/android-build.sh` builds it.

**A dedicated TV box.** On Debian 13 or Raspberry Pi OS, `sudo apt install tvbench-os` instead of `tvbench`: it boots straight to the home screen with no desktop.

**LG TVs (webOS 7 or later).** Install the `.ipk` from the [latest release](https://github.com/v0l/tvbench/releases/latest) with [Homebrew Channel](https://www.webosbrew.org) or developer mode. The app then updates itself from new releases, and asks first.

**Anything else on Linux.** The tarball for your architecture from the latest release.

## Build and run

You need a Rust toolchain, a Vulkan driver and the FFmpeg development libraries. This opens the home screen with a generated demo library and touches none of your settings:

```
TVBENCH_SKIP_SETUP=1 TVBENCH_CONFIG_DIR=$(mktemp -d) cargo run --release -p tv-app --bin tvbench
```

Arrow keys move, Enter selects, Escape goes back. `scripts/build <target>` builds a package for a target listed in `targets.toml` (for example `scripts/build webos`).

## State of things

This is a 0.1 release. What has run on real hardware, and what has only run in tests, is listed feature by feature in [docs/status.md](docs/status.md). TrueHD and DTS-HD passthrough are not done yet.

## Not here and never will be

No torrent, debrid or pirated sources, no ads, no trackers or telemetry, and no Google account or Google services. See [docs/privacy.md](docs/privacy.md).

## Help and development

Questions and bugs go to the [issue tracker](https://github.com/v0l/tvbench/issues). The crate layout and the test commands are in [docs/development.md](docs/development.md), and every document is listed in [docs/README.md](docs/README.md).

## Licence

MIT, see [LICENSE](LICENSE). Packages bundle FFmpeg under the LGPL, built without GPL parts; the notices ship inside each package.
