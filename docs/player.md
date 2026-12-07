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
lumina-video-core = { git = "https://github.com/lumina-video/lumina-video.git", rev = "d477f5fc2c6058ca1a0bcdd00c62ad0d326141b3" }
```

That is commit d477f5f on lumina-video main (the direct texture renderer, media tracks, chapters, HLS variants and the stream time pts fix). It is pushed, so the pin resolves from a fresh clone of tvbench with no override and `cargo metadata`, `cargo build` and `cargo test --workspace` work as they are. The committed `Cargo.lock` records the git source.

To build against a local lumina-video checkout while changing it, copy the example override and set the path (`/.cargo/config.toml` is in `.gitignore`):

```sh
cp .cargo/config.toml.example .cargo/config.toml
```

`Cargo.lock` gains 106 package names, 100 of them on the Linux build graph (194 crates before, 294 after), and ffmpeg-next 9.1 from the lumina-video bump for the Mac CI. The new top level crates and their licences:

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

## Playback measurement

`cargo run --release --example playbench -p tv-app [filter]` generates 10 s clips with ffmpeg (HEVC and H.264 at 1920x1080, 3072x1632 and 3840x2160, plus a 7.1 audio clip), plays them through `LuminaPlayer` with a 60 Hz poll loop and prints delivered frames per second, media seconds played, dropped frames, `pull_frame`, `get_next_frame` and `import_frame` time per frame, main thread CPU and process CPU. It exits non zero when playback runs slower than real time or `pull_frame` has a p95 over 8 ms at 1080p. `PLAYBENCH_ADAPTER` picks the wgpu adapter (default llvmpipe, a PCI bus id such as 0000:21:00.0 for GPU1), `PLAYBENCH_SECS` the seconds per clip. Real GPU runs go through `gpu-run 1`.

Cause found with it: `FrameScheduler::get_next_frame` returned `current_frame.clone()` on every poll, a deep copy of the planes, and `pull_frame` looped until the queue was empty. GStreamer gives system memory here (`vapostproc` is not installed, `nvh265dec` outputs CUDA memory that is downloaded), so every frame was a CPU frame and every poll copied it.

Baseline on master lumina (deep copy per poll), measured on GPU1 with the real NVDEC path, 60 Hz poll, 3 s per clip: 9.1 to 10.2 fps and 67 to 74 percent main thread CPU, see the comparison below.

After, same machine and run, GPU1 with the real NVDEC path (master lumina is the baseline above):

| clip | fps delivered | pull_frame per frame | main thread CPU |
| --- | --- | --- | --- |
| HEVC 1080p | 23.7 | 0.6 ms | 1.3 percent |
| H.264 1080p | 23.7 | 0.6 ms | 1.3 percent |
| HEVC 1080p with 7.1 audio | 23.7 | 0.6 ms | 1.3 percent |
| HEVC 1632p | 23.7 | 0.7 ms | 2.0 percent |
| H.264 1632p | 23.7 | 0.7 ms | 1.7 percent |
| HEVC 2160p | 23.7 | 1.2 ms | 3.0 percent |
| H.264 2160p | 23.7 | 1.4 ms | 3.0 percent |

The master baseline on the same GPU1 run, same clips: HEVC 1080p 9.9 fps and 67.8 percent main thread CPU, H.264 1080p 10.0 fps and 68.7 percent, HEVC 1080p with 7.1 audio 9.9 fps and 67.4 percent, HEVC 1632p 10.2 fps and 68.6 percent, H.264 1632p 10.2 fps and 69.2 percent, HEVC 2160p 9.1 fps and 74.3 percent, H.264 2160p 9.6 fps and 70.8 percent, with `pull_frame` 22 to 33 ms per frame. 23.7 of 24 is the 3 s window ending between frames and no frame was dropped. On lavapipe the same clips give 23.3 to 23.8 fps.

Two causes, found one at a time with the bench:

1. `get_next_frame` deep copied the frame on every poll, and `pull_frame` looped until the queue was empty. Fixed by sharing an `Arc` and handing each frame out once (`poll_new_frame`). That alone gave 17.5 fps on GPU1 and 20 fps on lavapipe.
2. About 7 frames were skipped in a burst every 1 to 2 seconds. The GStreamer decoder never fed its playback position to the audio clock (`current_time` was not implemented and the Linux decode thread did not pass the audio handle), so the scheduler waited 500 ms for an audio clock that never started, fell back to wall time and jumped ahead to catch up. A fake sink and a real PipeWire null sink behaved the same, so the sink was not the cause, and the keyframe interval made no difference. The fix is `current_time` on the GStreamer decoder and `DecodeThread::with_audio_handle` on Linux, covered by `lumina-video-core/tests/frame_pacing.rs` (red before, green after).

The 2160p H.264 clip gave no frame on lavapipe only because the generator was killed halfway by a memory limit, which left a truncated file. `ffprobe` and `gst-discoverer` reject the truncated file, the regenerated clip is H.264 Constrained Baseline level 5.1 and plays at 23.7 fps.

Use `PLAYBENCH_SINK=pulsesink PULSE_SINK=<null sink>` for a real sink, `PLAYBENCH_SINK_CHANNELS=2` to make the sink stereo only, `PLAYBENCH_GOP` for the keyframe interval and `PLAYBENCH_LOG=lumina_video_core=debug` for scheduler logs. The bench prints the sink channels and the negotiated sink caps: a 7.1 clip on a sink limited to 2 channels negotiates `audio/x-raw, format=F32LE, channels=2`.

The GPU1 numbers are the real NVDEC path (`zero_copy false`, a CPU download). Zero copy needs `vapostproc` or `vulkanh265dec` with DMABuf export, which this machine lacks or which lumina does not take yet. On the Pi 5 (unverified, it is the user's hardware) the v4l2 stateless decoder gives DMABuf frames that the Vulkan import can take, so it should take the zero copy path; V3DV does not decode video, so there is no Vulkan video decode there.

## Audio output

The sink is probed once (`audio_policy::SinkCaps`, channels from the real sink pad caps) and a capsfilter limits the sink to those channels, with audioconvert and audioresample in front, so a 7.1 source plays as stereo on a stereo sink and the sink opens as PCM, never as the source format. Tracks are ranked by `audio_policy::choose_track`: language first, then a track that fits the sink channels without downmix, bitstream formats (TrueHD, DTS-HD) last, then the default flag. Tracks with no decoder and no passthrough are marked unavailable in the audio menu with the reason and are never picked automatically or by hand. TrueHD with Atmos gives the 7.1 or 5.1 core, not objects, and the menu says `TrueHD (Atmos core)`. For Jellyfin direct play, when the default audio is TrueHD or DTS-HD the stream request carries the `AudioStreamIndex` of a playable track and the stream info says so.
