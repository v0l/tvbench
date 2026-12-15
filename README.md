# tvbench

A TV box that boots into a clean home screen for your Jellyfin library. No ads, no accounts, no Google.

[![licence: MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![ci](https://github.com/v0l/tvbench/actions/workflows/ci.yml/badge.svg)](https://github.com/v0l/tvbench/actions/workflows/ci.yml)

![Home screen with a hero, focus glow and rows](docs/media/home.webp)

Your TV box should show your own films and shows, not a wall of promoted ones. tvbench is a flashable image for the Raspberry Pi 5 that starts straight into a Google TV style home screen and talks to your Jellyfin server. It never asks for an account and never phones home. Its launcher draws every frame itself on the GPU, so it stays quick on a small board.

![Focus moves along a row and opens Details](docs/media/tour.gif)

## What you get

**Home.** A big hero for what to watch next, then rows for continue watching, next up and your libraries. Focus has a clear glow and moves with the arrow keys of any remote.

![Home with focus on a card](docs/media/home-focus.webp)

**Details.** Artwork, summary, play and resume, mark watched, and the seasons and episodes of a show.

![Details of a series with episodes](docs/media/details.webp)

**Search.** An on screen keyboard that works with a remote, and results as you type.

![Search with a result](docs/media/search.webp)

**Player.** Pick the audio track and the subtitles, jump by chapter, change the quality and the speed, and scrub with a time bubble. Subtitles in Latin, CJK and Arabic scripts lay out properly.

![Player with the audio track menu open](docs/media/player.webp)

**Apps.** One row for the other places you watch: Jellyfin, local files, DLNA servers, internet radio and a few web apps. Services that need Widevine (Netflix, Disney+ and the like) are listed as not working, with the reason, instead of failing quietly.

![Apps row](docs/media/apps.webp)

**Setup in under a minute.** On first boot it finds your Jellyfin server on the network, and you approve the box with Jellyfin Quick Connect from your phone. Wi-Fi is picked with the remote.

![Quick Connect code on the setup screen](docs/media/setup.webp)

**HDR.** HDR10 and HLG files are tone mapped to a normal SDR picture with the BT.2390 and BT.2100 formulas, and Details shows an HDR10 or HLG badge only when the file really is HDR. HDR output to the TV is not verified on hardware and is not implemented yet. See [docs/hdr.md](docs/hdr.md) for the on box checks.

Settings has your sources, quality, reduced motion, high contrast and a screensaver.

![Settings with the sources list](docs/media/settings.webp)

## How it works

```mermaid
flowchart LR
    Card[Pi 5 image on an SD card] --> Cage[cage kiosk compositor]
    Cage --> Launcher[Launcher in Rust on wgpu]
    Launcher --> Player[lumina-video with GStreamer]
    Launcher <--> Jellyfin[Your Jellyfin server]
    Player <--> Jellyfin
    Update[Signed update bundle] --> AB[RAUC, slot A and slot B]
    AB --> Card
```

The image is built with Buildroot. The launcher is one Rust program in `crates/tv-app`. Video is decoded by GStreamer and drawn by lumina-video on the launcher's own wgpu device, with the interface on top.

## Run it on your desktop in one minute

You need a Rust toolchain and a Vulkan driver. This opens the home screen above with a generated demo library, and touches none of your settings:

```
TVBENCH_SKIP_SETUP=1 TVBENCH_CONFIG_DIR=$(mktemp -d) cargo run --release -p tv-app --bin tvbench
```

Arrow keys move, Enter selects, Escape goes back. Drop `TVBENCH_SKIP_SETUP=1` to walk through the first boot setup instead.

## Put it on a Pi 5

```
scripts/build-image.sh pi5
scripts/flash.sh /dev/sdX
```

The first image build takes a few hours. `scripts/flash.sh` with no arguments lists the cards it is willing to write, and it refuses system disks.

The same image boots from an SD card or a USB disk, no separate build. The root is found by PARTUUID and the kernel has the USB storage, UAS and NVMe drivers built in. The Pi 5 default order is SD, then NVMe, then USB. A Pi 4 needs a bootloader with USB boot in `BOOT_ORDER` (`sudo rpi-eeprom-config`, a Pi 4 from 2020 on ships with it). Check a written disk by its stable name: `scripts/verify-card.sh image.img /dev/disk/by-id/usb-...`.

Status: built and tested in software, hardware check pending. The image builds, and under qemu it boots to the launcher and plays a video in software. The Jellyfin code is tested against a real Jellyfin container. A Pi 5 has not booted it yet, so hardware HEVC decode, V3D rendering, 4K, HDMI audio, CEC and the boot time are all unconfirmed. The checklist is in [docs/status.md](docs/status.md).

## Safe updates

An update is a signed file that is written to the slot the box is not running from. The new slot gets one try: if the launcher does not draw a frame within 90 seconds, the next boot goes back to the old slot, and the default only moves once the new system has proven itself. Power loss during a write, a corrupt bundle and a bad signature all leave the working slot untouched. The logic is tested against a simulated Pi firmware. See [docs/updates.md](docs/updates.md).

## Not here and never will be

No torrent, debrid or pirated sources, no ads, no trackers or telemetry, and no Google account or Google services. See [docs/privacy.md](docs/privacy.md).

## Developing

Crate layout, build and test commands and the screenshot tools are in [docs/development.md](docs/development.md). All documents are listed in [docs/README.md](docs/README.md).

## Licence

MIT, see [LICENSE](LICENSE). The image bundles GPL components, so a shipped image is distributed under their terms.
