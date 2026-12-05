# Player

tvbench plays video through `lumina-video-core`, the egui free half of our own lumina-video crate (checked out at `~/git/lumina-video`, branch `tvbench-direct-texture`, depended on by path from `crates/tv-app`). `cargo tree -i egui` finds nothing in the tvbench tree. mpv is still the default `Player` until the overlay lands.

## How a frame reaches our texture

1. GStreamer decodes (`uridecodebin3`, VA-API where present) and hands frames to an appsink.
2. `lumina_video_core::gpu_video::VideoRenderer` is created on tv-render's own `wgpu::Device`. `import_frame` turns a decoded frame into plane textures on that device: a DMABuf import into Vulkan when the decoder gives one (zero copy), otherwise an upload of the CPU frame.
3. `draw_placed` draws the frame as a textured quad with the YUV to RGB conversion in lumina's WGSL, honouring fit, fill and stretch (fill crops the texture, so it never leaves the viewport).
4. `tv-app/src/lumina_player.rs` (`LuminaPlayer`) wraps this behind the `Player` trait. The scene pass draws the video first, the UI is drawn over it.

No egui type appears anywhere on this path.

## What the backend gives, per feature

| Feature | Route | State |
|---|---|---|
| Play, pause, seek, volume, mute | `CorePlayer` | verified on lavapipe |
| Audio track list and selection | GStreamer stream collection and `select-streams` | verified (two track mkv) |
| Embedded text subtitles | text pad into an appsink, cues stored per stream | verified, filtered by selected track |
| External SRT and VTT | `lumina_video_core::subtitles` | existing parser |
| Image subtitles (PGS, VOBSUB) | listed as bitmap, not selectable | ask the provider to burn them in |
| Chapters | GStreamer TOC | verified (two chapters with titles) |
| HLS and DASH variants | master playlist parsed, selection pins min and max bitrate on the adaptive demuxer | verified with a generated HLS master over loopback |
| Jellyfin quality | provider side (transcode profiles), not the backend | not started |
| Speed | flush seek with a rate, scheduler clock scaled | verified |
| Aspect | `place_video` | verified by pixel readback |
| Audio sink | `linux_video::set_audio_sink`, default alsasink | verified with a fakesink |

## Platforms

| Platform | Decode | Texture handoff | Tested |
|---|---|---|---|
| Linux desktop | GStreamer, VA-API | DMABuf to Vulkan, CPU upload fallback | this machine, CPU path on lavapipe |
| Raspberry Pi 5 | GStreamer, v4l2 stateless HEVC | DMABuf to V3DV | not verified |
| macOS | VideoToolbox | IOSurface import exists in core | track and variant methods not implemented, untested |
| Windows | Media Foundation | D3D11 shared handle, behind a feature | untested |
| Android | ExoPlayer | AHardwareBuffer | untested |

Track, subtitle, variant and speed methods default to an error on backends that do not implement them, so the other platforms still compile and play.

## HDR and passthrough

The renderer converts BT.601 and BT.709 video range and full range YUV to an 8 bit SDR target. There is no HDR output and no audio passthrough, so the UI must not show an HDR badge.

## Pi 5 checks (unverified, run on the box)

```sh
gst-inspect-1.0 | grep -i "v4l2slh265dec\|v4l2slh264dec"
gst-launch-1.0 filesrc location=movie.mkv ! matroskademux ! h265parse ! v4l2slh265dec ! fakesink -v
vulkaninfo --summary | grep -i "deviceName\|apiVersion"
vulkaninfo | grep -i "VK_EXT_external_memory_dma_buf\|VK_EXT_image_drm_format_modifier"
GST_DEBUG=gstvideodecoder:4 tvbench 2>&1 | grep -i dmabuf
```

The last line shows whether frames arrive as DMABuf. Record the result here once run.

## The overlay

`overlay.rs` holds the pure logic (key handling, chip wrapping, scrub speed, chapter jumps), `controls.rs` maps it onto the player and the track, quality, speed and picture menus, and `overlay_view.rs` paints it in the launcher's look: frosted glass bar, paper text, focus glow, the seek bar as the one distinctive element with chapter ticks and a time bubble.

Keys: any key shows the bar. Left and right scrub when the bar is idle and Select commits one seek. Up and down move between the seek bar and the chips, left and right move along the chips, Select acts. Back closes a menu, then the bar, then stops playback. The bar hides after 5 seconds, never while paused or in a menu, and reduced motion removes the fade. Chips wrap to more rows instead of leaving the bar. Floating pieces (skip intro, next episode card, buffering, stalled) sit above the bar and move with it. Subtitles come from the embedded text cues or an external track, with size, plate and delay in `Prefs`.

Pointer and touch: moving the pointer over the video shows the bar and the cursor stays hidden over the picture (`App::cursor_visible` is false while a video plays). Hovering a chip or a menu row moves focus to it, a click acts on it, a click outside an open menu closes it, a click on the bare video toggles pause, and a click on the skip button or the next episode card acts. Pressing or dragging on the seek bar scrubs and releasing seeks; a touch tap or drag on it does the same. The hit rectangles come from `overlay_view::paint`, which returns `PlayerHits`, and `App::register_seek_bar` hands the bar to the input translator each frame. `tests/player_pointer.rs` drives all of it with real pointer and touch events against the fake backend.

Every state is a scene in `scenes::PLAYER_SCENES` (bar hidden, bar, movie bar, seek, scrub, chapters, audio, subtitles, quality, speed, picture, info, paused, skip intro, next episode, buffering, stalled, subtitle) with a 15 track list in English, CJK and Arabic, 30 chapters with long names and a 120 character title, and `tests/stress_layout.rs` checks all of them at the 8 window sizes.

The default player is `LuminaPlayer`; `TVBENCH_PLAYER=mpv` selects the old process player. Quality, recovery, stalls, skip intro and the next episode countdown live in `Playback`, with tests in `playback.rs` against the fake backend.

## Depending on lumina-video-core

`crates/tv-app/Cargo.toml` pins lumina-video-core by git and commit:

```toml
lumina-video-core = { git = "https://github.com/lumina-video/lumina-video.git", rev = "5b0c1ea5bf9b4c6e47f54be5b8a0d6d9a48efc46" }
```

That commit is the head of the local branch `tvbench-direct-texture` in the lumina-video checkout. The branch has not been pushed and pushing it is the user's step, not the agent's: until the user pushes it, a clone cannot fetch the pin and `cargo metadata` fails with a fetch error. Anyone who has the branch checked out locally builds through an override that is not committed:

```sh
git -C ~/git/lumina-video checkout tvbench-direct-texture
cp .cargo/config.toml.example .cargo/config.toml
```

Then edit the path in `.cargo/config.toml` to the checkout. `/.cargo/config.toml` is in `.gitignore`. With the override in place `cargo metadata`, `cargo build` and `cargo test --workspace` work from a fresh clone of tvbench. The committed `Cargo.lock` was resolved under the override, so its lumina-video-core entry has no git `source` line. Once the branch is pushed, delete the override and run `cargo update -p lumina-video-core` once to record the git source, then commit the lock.

`Cargo.lock` gains 106 package names, 100 of them on the Linux build graph (194 crates before, 294 after). The new top level crates and their licences:

| Crate | Licence |
|---|---|
| lumina-video-core | MIT or Apache-2.0 |
| gstreamer, gstreamer-app, gstreamer-video, gstreamer-allocators, gstreamer-base and the sys crates, glib, gio-sys, gobject-sys | MIT (some MIT or Apache-2.0) |
| cpal, alsa, alsa-sys | Apache-2.0, MIT |
| opus, audiopus_sys | MIT or Apache-2.0, ISC |
| symphonia-core, symphonia-codec-aac | MPL-2.0 |
| tokio, hyper, hyper-util, hyper-rustls, h2, http-body-util, tokio-rustls, tokio-util, mio | MIT, some with Apache-2.0 or ISC |
| poll-promise, crossbeam-channel, dasp_sample, drm-fourcc, khronos-egl, glow | MIT, Apache-2.0, Zlib |
| idna, url, icu_* | MIT or Apache-2.0, Unicode-3.0 |

Symphonia is MPL-2.0, which is file level copyleft and fine for linking. No crate in the tree is GPL.

The GStreamer bindings are crates; the GStreamer libraries and plugins are system packages. GStreamer core and the plugins the player uses (playback, typefind, matroska, isomp4, coreelements, app, videoconvertscale, audioconvert, audioresample, volume, alsa, va, vulkan) are LGPL. The `libav` decoder plugin is LGPL too. The only GPL plugin found on this machine is the `x264` encoder, which tvbench never loads, so keep it out of the flashable image.

## Subtitle settings

Settings, Display has five subtitle rows: size (28 to 72 px), plate on or off, plate opacity, position above the bottom edge, and delay in 0.1 s steps. Left and right change a value and Select steps it forward. The values are saved to `subtitles.json` in the config directory and copied into `Controls.prefs`, so a change shows on the next frame of a running video. External subtitle tracks the provider lists (Jellyfin external srt) appear in the subtitle menu after the embedded ones, marked External, and are fetched and parsed when picked.

## Trickplay in the scrub bubble

When the provider has a trickplay sheet for the item (Jellyfin `/Videos/{id}/Trickplay/{width}/{n}.jpg`), the time bubble above the bar shows the thumbnail for the scrub time, cropped from the tile sheet. Without trickplay the bubble shows the time only.

## Tests

- `lumina-video-core/tests/gpu_video.rs`: a generated video decoded into a texture on lavapipe, pixel read back.
- `lumina-video-core/tests/media_info.rs`: tracks, chapters, subtitle cues, audio selection and speed on a generated mkv.
- `lumina-video-core/tests/hls_variants.rs`: variants from a generated HLS master.
- `tv-app/tests/lumina_player.rs`: `LuminaPlayer` playing the same file, resume offset, failure on a missing file, draw modes by pixel.
- `tv-app/src/playback.rs`: widened trait and session state with the fake backend.

Run them with `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`.
