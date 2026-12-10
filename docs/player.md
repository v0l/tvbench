# Player

tvbench plays video through `lumina-video-core`, the egui free half of the lumina-video crate. `cargo tree -i egui` finds nothing in the tvbench tree. Hardware results are in [status.md](status.md).

## How a frame reaches the screen

1. GStreamer decodes (`uridecodebin3`, a stateless V4L2 decoder on the Pi, VA-API where present) and hands frames to an appsink.
2. `lumina_video_core::gpu_video::VideoRenderer` is created on glass_bench_render's own `wgpu::Device`. `import_frame` turns a frame into plane textures: a DMABuf import into Vulkan when the decoder gives one, otherwise an upload of the CPU frame.
3. `draw_placed` draws the frame as a textured quad with the YUV to RGB conversion in WGSL, honouring fit, fill and stretch.
4. `tv-app/src/lumina_player.rs` (`LuminaPlayer`) wraps this behind the `Player` trait. The scene pass draws the video first and the UI over it.

Frame pacing depends on the decoder feeding its position to the audio clock (`current_time`, `DecodeThread::with_audio_handle`), covered by `lumina-video-core/tests/frame_pacing.rs`. `get_next_frame` shares an `Arc` and hands each frame out once, so a poll never deep copies the planes.

## What the backend gives

| Feature | Route |
|---|---|
| Play, pause, seek, volume, mute, speed | `CorePlayer`, speed is a flush seek with a rate |
| Audio tracks | GStreamer stream collection and `select-streams` |
| Embedded text subtitles | text pad into an appsink, cues kept per stream |
| External SRT and VTT | `tv_core::media_policy::subtitles` |
| Image subtitles (PGS, VOBSUB) | listed, not selectable, the provider should burn them in |
| Chapters | GStreamer TOC |
| HLS and DASH variants | master playlist parsed, selection pins min and max bitrate |
| Aspect | `place_video` |
| Audio sink | `linux_video::set_audio_sink`, the `tvbenchaudiosink` bin: system default through `pipewiresink`, `pulsesink` or `autoaudiosink` when a sound server runs, `alsasink` direct on the kiosk image, see [audio.md](audio.md) |
| Jellyfin quality | provider side, through transcode profiles |

Track, subtitle, variant and speed methods default to an error on backends that do not implement them, so other platforms still compile and play. The Linux GStreamer path is the one tvbench ships. macOS (VideoToolbox), Windows (Media Foundation) and Android (ExoPlayer) backends exist in lumina and are not exercised here.

The renderer converts BT.601 and BT.709 YUV, video and full range, to an 8 bit SDR target. HDR10 and HLG are tone mapped to SDR, see [hdr.md](hdr.md). There is no HDR output (not verified on hardware) and no audio passthrough.

## The overlay

`overlay.rs` holds the pure logic (keys, chip wrapping, scrub speed, chapter jumps), `controls.rs` maps it onto the player and the track, quality, speed and picture menus, and `overlay_view.rs` paints it: a frosted bar, the seek bar with chapter ticks and a time bubble.

Keys: any key shows the bar. Left and right scrub when the bar is idle and Select commits one seek. Up and down move between the seek bar and the chips, left and right move along the chips, Select acts. Back closes a menu, then the bar, then stops playback. The bar hides after 5 seconds, never while paused or in a menu, and reduced motion removes the fade. Chips wrap to more rows. The skip intro button, next episode card, buffering and stalled notices sit above the bar and move with it.

Pointer and touch: moving over the video shows the bar and the cursor stays hidden (`App::cursor_visible` is false while a video plays). Hovering a chip or row moves focus, a click acts, a click outside a menu closes it, a click on bare video toggles pause. Pressing or dragging the seek bar scrubs and releasing seeks, and touch does the same. Hit rectangles come from `overlay_view::paint` as `PlayerHits`, and `App::register_seek_bar` hands the bar to the input translator every frame.

Quality, recovery, stalls, skip intro and the next episode countdown live in `Playback` (`playback.rs`), tested against a fake backend.

Every overlay state is a scene in `scenes::PLAYER_SCENES` with a 15 track list in English, CJK and Arabic, 30 chapters with long names and a 120 character title. `tests/stress_layout.rs` checks all of them at the eight window sizes.

## Playback info

For a live channel the Info key and chip open the programme panel (see [live-tv.md](live-tv.md)); the stats chip opens the panel below.

The info key, the keyboard I, or the stats chip at the right end of the bar opens a two column glass panel above the bar. It is at most 60 percent of the screen height, scrolls with the focused row, refreshes once a second and Back closes it. A value that does not fit ends in an ellipsis and the footer shows the full text of the focused row. Rows come from `playback_info::PlaybackInfo`, a pure model built from the provider report, the stream info, the colour info and a `PipelineReading` from the player. A row with no source says unknown, or is left out when it only makes sense with data (dropped frames, buffer, last 10 seconds).

| Section | Row | Where it comes from |
|---|---|---|
| Playback | Play mode, Video, Audio copied or re-encoded, Why, Container | `Provider::play_report` (Jellyfin and Emby read `/Sessions`: `PlayState.PlayMethod`, `TranscodingInfo`), else the stream info. Local folders report direct play, other providers report unknown. Reason codes such as `AudioCodecNotSupported` are shown as plain words. |
| Video | Codec with profile and level, Source, Decoded, Bitrate, Decoder, Frames, Playing at | Jellyfin media source for the source. The decoded size, current fps and late frames come from the lumina sync metrics. Dropped frames are counted from gaps in frame timestamps. The decoder is the last decoder element GStreamer created, hardware or software from its klass. |
| HDR | Range, Handled as, Output, Why SDR, HDMI link, Verified | `ColourInfo`, `decide_hdr_output` and the `hdmi-state` file. HDR output is marked not verified on hardware, see [hdr.md](hdr.md). |
| Audio | Track, Language, Sample rate, Bitrate, Output, Passthrough, Downmix, Picked | The selected track and the negotiated sink caps. Everything is decoded to PCM, so Passthrough always says not supported yet. Picked says why a different track than the default was chosen. |
| Subtitles | Track, Format, Drawn | Burned in by the server only when the server report lists the subtitle codec as a transcode reason. |
| Network | Source, Buffer, Last 10 s | The host only, never a path or token. Buffer is the pipeline buffering percent. |

The average bitrate over the last 10 seconds is not measured by the pipeline yet, so that row is left out.

## Live channels in the panel

A live channel has no provider report, so the panel fills from the stream itself: Play mode reads `Live, satellite` (from the `msys` of the url), Container comes from the stream container (`MPEG-TS`), and Codec, profile, level, size, frame rate, Scan and Bitrate come from `scan_probe` (SPS and sequence headers, bitrate counted over the first seconds of the elementary stream). Network shows the Transponder (frequency, polarisation, symbol rate) and a Signal row of the form `82 percent, quality 80, locked`. Below a design width of 1400 the panel is one column with the label above the value, so no value is ellipsised at phone width (`tests/live_panel.rs`).

## Audio description

A track is an audio description when the PMT says so: the ISO 639 language descriptor audio type 3 (visual impaired commentary), or the AC-3 component type and AAC descriptor mix flags, read by `tv_core::audio_desc::PmtFinder` from the transport stream during the scan probe. Types 1 (clean effects) and 2 (hearing impaired) are never descriptions. Only when the PMT gives no type does the language code (`NAR`, `AD`, `QAD`, `VIS`) or the title decide. The real BBC One CI HD PMT tags its description track `NAR` with type 0, so the code is what catches it there. When the player picked such a track the session selects the first main track instead, preferring English, once per start; a later user choice is kept. The audio menu labels the track `Audio description`.

## Playback outlook

`tv_core::outlook::playback_outlook(stream, decoder_caps, display)` is a pure function that says before playback whether this box can play a stream smoothly: `Smooth`, `HardwareDecodeMissing { codec, profile, bit_depth, resolution }` or `TooSlowForResolution { measured_fps, needed_fps }`. It never uses a threshold of its own.

| Input | Where it comes from |
|---|---|
| Codec, profile, bit depth, size, frame rate | The provider's `StreamInfo` from `Quality::quality` (Jellyfin `MediaStreams`: `Codec`, `Profile`, `BitDepth`, `Width`, `Height`, `RealFrameRate`) |
| Hardware decoders | `platform::hardware_decoders`: the sink pad caps (codec, profiles, maximum width and height) of every GStreamer video decoder whose klass says Hardware. Unknown until probed, and an unknown list never warns |
| Measured rates | `platform::measurements_in`: finished benchmark runs on this box (decoder, hardware flag, source size, decoded fps). A run has no bit depth, so a measurement can raise TooSlow but cannot clear a missing decoder |
| Needed rate | The stream's own frame rate, capped by the display refresh rate. TooSlow needs a measured rate below 90 percent of it (the same ratio as the conformance suite) |
| Server | `QualityOptions::can_transcode` (Jellyfin and Emby: the user policy allows video transcoding) and the per source `allow_transcode` option |

The Details screen asks for this when it opens. If the outlook warns, a chip with an icon sits under the buttons: "This video has no hardware decoder on this box, playback may stutter." It is focusable and never blocks Play. With `allow_transcode` on and a server that can transcode, a second row `Play transcoded: HEVC 1920x1080` starts `Quality::stream_with("transcode:CODEC:WxH")`. The target is a codec the box decodes in hardware at 8 bit, no larger than the display or the decoder limit, stepped down until the measured rate is enough. Without the setting, or a server that cannot transcode, the chip says so and points to Settings, Sources. Nothing switches to transcode by itself.

The Jellyfin request for a transcode turns direct play and direct stream off, sends a device profile with the target codec and a `CodecProfiles` limit on width, height and `VideoBitDepth` 8, and fails when the server offers no transcode. A transcode option is refused when `allow_transcode` is off for that source.

The choice is kept per title for the session (`Env::choices`). The playback info panel shows it as an Outlook row under Play mode: the reason for the warning, or `Transcoded by your choice`. `allow_transcode` is a per source option in the provider list, default off, written through `Book::set_option` so a write that drops a source is refused.

Tests: the table and property tests in `outlook.rs`, `tests/playback_outlook.rs` (key path, Back, session choice, layout at 1280x720, 1920x1080, 3840x2160 and phone widths; set `TVBENCH_STILLS_DIR` to write the stills), the provider test in `tv-providers/tests/emby.rs`.

## Decoder fallback and failure wording

A decoder that fails before the first frame (start, caps negotiation, allocation) does not leave a dead player, and one failure does not give up hardware. `Playback` plans an ordered list of candidates when the stream starts (`decode_attempts::Attempts`, see [decode.md](decode.md)), pins the first one for this pipeline (`Player::pin_decoder`) and starts the url. On an error before the first frame, or no first frame within `stall_after_secs`, it records the reason, pins the next candidate and starts again at the same position, until every candidate is spent and software plays. A failed hardware candidate is remembered for the session per decoder, device, codec, profile and size class, so a zap or a seek does not retry it. Each new `play` clears the pin, which puts every rank back.

The playback info panel shows the winner in the Decoder row (`nvh265dec on GPU 1`), then one `Tried ...` row per attempt with its plain reason, and a `Decoder result` row when software won after hardware was tried (`no hardware decoder could start: ...`). These rows show before the first frame. When software won after a hardware attempt, the `Decoder note` row keeps the older warning wording. The attempts go to the log at info level, one line per attempt (`decoder attempt: Tried GPU 0 nvh265dec: playing`) and one `decoder result` line when software won after hardware was tried. The benchmark run keeps the note in the json notes. A failure after the first frame is reported as before and a benchmark run still records `player_error`.

Failure text shown to a person goes through `play_failure::plain`: element names and the raw GStreamer chain are replaced by one sentence. The toast wraps to three lines inside the safe area, and `tests/toast_layout.rs` checks the longest known failure string at phone, 720p, 1080p and 4K widths.

On a desktop with an NVIDIA driver, GStreamer's `va` plugin rejects the NVIDIA VA driver, so `vapostproc` does not exist and lumina uses NVDEC with a CPU copy. That path plays the fixture cuts, see `tests/playback_suite.rs`, which also plays a cut with the hardware decoders left on.

## Subtitles

Settings, Display has five subtitle rows: size (28 to 72 px), plate on or off, plate opacity, position above the bottom edge and delay in 0.1 s steps. Values are saved under the `subtitles` setting in `config.db` and copied into `Controls.prefs`, so a change shows on the next frame. External tracks the provider lists appear in the subtitle menu after the embedded ones and are fetched and parsed when picked.

## Trickplay

When the provider has a trickplay sheet for the item (Jellyfin `/Videos/{id}/Trickplay/{width}/{n}.jpg`), the time bubble shows the thumbnail for the scrub time, cropped from the tile sheet. Without one the bubble shows the time only.

## Audio output

The output, channel count, volume, mute and delay come from the settings in [audio.md](audio.md). The sink is probed once (`audio_policy::SinkCaps`, channels from the real sink pad caps) and a capsfilter limits the sink to those channels, with audioconvert and audioresample in front. A 7.1 source plays as stereo on a stereo sink and the sink opens as PCM, never as the source format.

`audio_policy::choose_track` ranks tracks: language first, then a track that fits the sink channels without downmix, bitstream formats (TrueHD, DTS-HD) last, then the default flag. Tracks with no decoder and no passthrough are marked unavailable in the menu with the reason and are never picked. TrueHD with Atmos gives the 7.1 or 5.1 core, shown as `TrueHD (Atmos core)`. For Jellyfin direct play, when the default audio is TrueHD or DTS-HD the stream request carries the `AudioStreamIndex` of a playable track.

## Audio health

The Audio section of the playback info panel ends with health rows: audio buffer, A/V drift (audio position against video PTS), late and discontinuous buffers seen at the sink pad, CPU wait of the audio thread per second (`thread_clock`), and for live streams continuity counter errors per minute, the longest gap between audio PES packets, and the source peak against mean rate. `audio_health::AudioHealth::verdict` names the likely cause: starved of CPU, bursty source, stream errors, sink underrun, A/V drift, or video slower than the source rate. With `TVBENCH_TRACE_LOOP` set the same numbers print every 5 seconds as `audio-health` lines. The thresholds come from the stream itself: a gap in the source or a CPU wait counts only when it is longer than the audio buffer queued at the sink, and A/V drift is judged against the usual lip sync tolerance (audio at most 45 ms early or 125 ms late), the only fixed numbers. PipeWire xruns of our stream come from `pw-top` (read only, cached). The live source is tapped by `stream_tap` over its own HTTP connection for continuity errors, audio gaps and silence between reads. `cargo run --example audio_health_run -- <url> <seconds> [sink]` plays a URL headless on the software renderer and prints the trace lines. The cause of the reported stutter is not yet established from a real capture.

## Media badges

Details shows up to four pills under the meta line, Home and Search cards show a corner pill for resolution and HDR only. They come from `MediaItem::badges()` in `tv-core/src/badges.rs`, built from the source's own stream info (`MediaItem::media`) and its `ColourInfo`. A provider that does not know a field leaves it empty and the badge does not show. Nothing is rounded up to an invented "HD".

| Badge | Derived from |
|---|---|
| Resolution | the real frame size: 8K for width 7000 or more, 4K for width 3200 or more or height 2000 or more, 1080p for width 1800 or more or height 1000 or more, 720p, else SD. A 1920x800 scope film is 1080p |
| HDR | `ColourInfo`: HDR10, HDR10+, HLG, or the Dolby Vision path wording. SDR shows nothing |
| Audio | the best audio track by family, then channels. Channels from the stream, else its layout text |
| Video codec | HEVC, H.264 or AV1 when the codec is one of them |
| Subtitles | SDH when a subtitle stream is flagged hearing impaired or titled SDH, CC for EIA 608 or 708 |

Dolby Atmos is shown only for TrueHD or Dolby Digital Plus when Jellyfin's `AudioSpatialFormat` is `DolbyAtmos`, or the stream profile or title says Atmos. DTS:X is shown only for DTS when the flag is `DTSX` or the profile or title says DTS:X. A TrueHD track with neither is TrueHD 7.1, never Atmos. The codec alone never makes a spatial claim.

Badges drop in the order resolution, HDR, audio, video codec, subtitles, and never past four. When the audio output cannot play the source as it is (no passthrough for that format, or fewer channels than the source, or a spatial track decoded as plain channels), Details adds a quiet line under the pills such as `plays as 5.1 on this box`, read from the audio settings and the receiver ELD (see [audio.md](audio.md)), the same data the track ranking uses.

## Depending on lumina-video-core

`crates/tv-app/Cargo.toml` pins lumina-video-core by git and commit, so a fresh clone builds with no override. To build against a local checkout, copy the example override (`/.cargo/config.toml` is ignored by git):

```sh
cp .cargo/config.toml.example .cargo/config.toml
```

All new crates are MIT, Apache-2.0 or similar. Symphonia is MPL-2.0, which is file level copyleft and fine for linking. No crate in the tree is GPL. The GStreamer libraries and plugins are system packages, all LGPL in the image. A GPL plugin such as the `x264` encoder must stay out of the image.

## Measuring playback

`cargo run --release --example playbench -p tv-app [filter]` generates 10 s clips with ffmpeg (HEVC and H.264 at 1920x1080, 3072x1632 and 3840x2160, plus a 7.1 clip), plays them through `LuminaPlayer` with a 60 Hz poll loop and prints delivered fps, dropped frames, `pull_frame`, `get_next_frame` and `import_frame` time per frame, and CPU use. It exits non zero when playback runs slower than real time or `pull_frame` has a p95 over 8 ms at 1080p.

Settings: `PLAYBENCH_ADAPTER` picks the wgpu adapter (default llvmpipe, or a PCI bus id), `PLAYBENCH_SECS` the seconds per clip, `PLAYBENCH_SINK`, `PLAYBENCH_SINK_CHANNELS`, `PLAYBENCH_GOP` and `PLAYBENCH_LOG=lumina_video_core=debug`.

Zero copy needs a decoder that gives DMABuf frames. A stateless V4L2 decoder does on the Pi, and V3DV has no Vulkan video decode, so the decode itself is the V4L2 block.

## Checks on a Pi

```sh
gst-inspect-1.0 | grep -i "v4l2slh265dec\|v4l2slh264dec"
gst-launch-1.0 filesrc location=movie.mkv ! matroskademux ! h265parse ! v4l2slh265dec ! fakesink -v
vulkaninfo | grep -i "VK_EXT_external_memory_dma_buf\|VK_EXT_image_drm_format_modifier"
GST_DEBUG=gstvideodecoder:4 tvbench 2>&1 | grep -i dmabuf
```

The last line shows whether frames arrive as DMABuf. Record the outcome in [status.md](status.md).

## Live tuner streams

A `tuner` channel gives the player one URL and `container = mpegts`: `rtsp://host:554/?src=1&freq=...&pids=...` for SAT>IP, the device's `/auto/v<channel>` HTTP address for an HDHomeRun, and a loopback `http://127.0.0.1:port/live.ts` that the app serves from `/dev/dvb` for a local card. The scan and guide code in `tv-providers::tuner` reads transport stream sections itself and never goes through the player.

Gaps against what the player can be shown to do, none checked with a real stream: `uridecodebin3` should play MPEG-TS with several audio PIDs and list them as tracks, DVB subtitles (PES private data with a subtitling descriptor) are image subtitles and so listed but not selectable, teletext is not decoded, and an `rtsp://` SAT>IP URL needs the GStreamer `rtspsrc` plugin in the image. A minisatip channel uses the HTTP form `http://host:8875/?src=1&freq=...&pids=...` as its stream URL, so the player needs no `rtspsrc` plugin for it. The info panel shows Signal (lock, level, quality, polled from the provider every 2 seconds) and Zap time for a live channel, and Page Up and Page Down change channel.

## Audio only streams

`Player::start_audio_only` plays a stream with no video track (a satellite radio service). The lumina video path needs a first video sample, so it never starts one; the audio only path does not create a video sink. See [live-tv.md](live-tv.md).
