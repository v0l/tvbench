# Decisions

Each entry says what was chosen, why, and what was rejected.

## Linux kiosk instead of Android TV

Chosen: a Buildroot Linux image running the cage kiosk compositor and a Rust launcher.

Why: the home screen is ours and the whole stack is open. The Pi 5 decodes HEVC in hardware through the stateless V4L2 driver, and Linux gives the full path (V4L2, DMABuf, Mesa v3d). Boot time and image size are ours to control. A/B updates with automatic fallback are possible with the Pi firmware.

Rejected: Android TV builds for the Pi (the Pi specific parts are non commercial licensed, we depend on one maintainer, there is no automatic rollback, and Android has no codec advantage on this chip). LibreELEC or Kodi, because the UI is the thing being replaced.

The Pi 5 has no H.264 hardware decoder, so H.264, AV1 and VP9 decode in software on the four cores. Jellyfin should transcode what the box cannot play.

## wgpu and an own renderer instead of egui, Slint or vello

Chosen: winit and wgpu with a small instanced 2D renderer.

Why: a launcher draws a few hundred rounded rectangles and images, not arbitrary paths. A signed distance field shader gives crisp edges, glows and shadows, and the same code runs on Vulkan (V3DV), Metal and DX12. Focus needs exact rectangles, so layout is hand written.

Rejected: egui and Slint, which pull in their own widget model and focus handling and were a poor fit for a remote driven, animated home screen. vello, which needs compute shaders and a large storage budget that a Pi class driver handles poorly.

## Home screen layout: hero on top, rows below

Three layouts were built on the real renderer and compared: a hero with rows (Google TV style), a full screen backdrop with one dock of cards (Apple TV style) and a left rail with a grid and detail panel (Plex style).

Chosen: the hero with rows. It reads best from 3 m, holds the most rows and gives the hero a large backdrop for blur and crossfades. The dock is calm but slow for browsing, and the rail layout cuts long titles hard in narrow cards. The rail shape suits the Movies and Shows library pages and its panel is reused there.

## Buildroot instead of a general distribution

Chosen: Buildroot with an external tree in `buildroot/`.

Why: a read only squashfs root with only what the box needs, a short boot, a small image (budget 400 MB) and a build that is the same for the Pi and for qemu.

Rejected: Raspberry Pi OS or Debian images, which carry a package manager, services and a larger root that is harder to make read only and update as a whole.

## RAUC with the Pi tryboot flag

Chosen: two slots, RAUC with a custom backend, and the firmware `tryboot` one shot flag with `autoboot.txt`.

Why: a new slot is tried once and the default only moves after the launcher draws a frame, so a bad update falls back on its own. The Pi firmware, not U-Boot, is the bootloader because U-Boot lacks PCIe support for the BCM2712. See [updates.md](updates.md).

Rejected: updating in place or by recovery zip, which have no automatic way back.

## lumina-video for playback

Chosen: `lumina-video-core` with FFmpeg as the demuxer, the audio decoder and the software video fallback, hwmedia for hardware decode, drawing decoded frames into the renderer's own wgpu device. tvbench owns the decoder choice per device and the audio output.

Why: no second window, tracks, chapters, subtitles and HLS variants come from one crate, and the hardware decoder and device are picked by tvbench, so a failure on one GPU moves to the next. GStreamer was dropped by lumina itself. See [player.md](player.md) and [decode.md](decode.md).

Rejected: a separate mpv process controlled over its IPC socket, which cannot share a texture with the launcher and handed the window back and forth.

## Jellyfin first, many sources behind one trait

Chosen: Jellyfin as the first backend, with Quick Connect so no account is needed, behind a provider trait that Emby, local folders, DLNA, radio and out of process providers also implement.

Why: Jellyfin is open, self hosted and has a stable HTTP API. The UI renders by media kind and capability and never branches on a provider name, so new sources need no UI work. See [providers.md](providers.md).

Rejected: torrent, debrid and pirated sources, as a non goal. WASM providers, because the component tooling is still moving and a provider needs network and file access anyway.

## Web apps in a kiosk browser, no Widevine

Chosen: web apps open in a separate kiosk browser with a private profile each, and DRM services are listed as not supported. See [apps.md](apps.md).

Rejected: shipping Widevine, which needs a licence agreement with Google.
