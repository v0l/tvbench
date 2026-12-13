# Player

tvbench plays video through `lumina-video-core`, the egui free half of the lumina-video crate. `cargo tree -i egui` finds nothing in the tvbench tree. Hardware results are in [status.md](status.md).

## How a frame reaches the screen

1. FFmpeg demuxes and a decoder picked per stream decodes: hwmedia on a GPU or render node when it accepts the stream, else FFmpeg software. tvbench opens the decoder itself on a `tvbench-open` thread (`decoder_probe::open_pinned`) and hands it to `CorePlayer::with_decoder`, see [decode.md](decode.md).
2. `lumina_video_core::gpu_video::VideoRenderer` is created on glass_bench_render's own `wgpu::Device`. `import_frame` turns a frame into plane textures by uploading the CPU frame.
3. `draw_placed` draws the frame as a textured quad with the YUV to RGB conversion in WGSL, honouring fit, fill and stretch.
4. `tv-app/src/lumina_player.rs` (`LuminaPlayer`) wraps this behind the `Player` trait. The scene pass draws the video first and the UI over it.

Frame pacing follows the audio clock: tvbench's audio thread (`audio_pipe.rs`) decodes the audio with lumina's `MediaAudioDecoder`, writes it to the ALSA output and feeds lumina's `AudioHandle`, which the scheduler uses as its master clock. `get_next_frame` shares an `Arc` and hands each frame out once, so a poll never deep copies the planes. Probe threads hold only a `Weak` to the player state, so the renderer and every wgpu object are dropped by the player (`tests/radio_live.rs`, `probe_threads_never_own_the_player_state`).

The audio and the video open their own connection to the source, so on a live stream each sees a different first PTS. The audio pipe is given the video's origin (`Settings::origin`, the earliest start of the video container), so both PTS are on one timeline; with its own origin the audio of a SAT>IP join started 5 to 6 s after the picture and the scheduler then added a one shot bias of the same size. The audio clock is the samples written minus what the ALSA device still holds (`snd_pcm_delay`), so the clock is the moment a sample is heard. A frame is shown when its PTS is no more than half a frame interval ahead of that clock, which keeps the picture within one frame of the sound and holds the first frame of a live join until the sound reaches it instead of rebasing. The decoder paces itself on its own wall clock only when the stream has no audio; with audio it decodes as fast as the queue allows.

## What the backend gives

| Feature | Route |
|---|---|
| Play, pause, seek, volume, mute, speed | `CorePlayer` for video, the audio pipe for sound; speed resamples the audio and scales the clock |
| Audio tracks | FFmpeg streams, `MediaInfo::audio_tracks`; a switch reopens the audio decoder at the current position |
| Embedded text subtitles | FFmpeg subtitle decoders, cues kept per stream |
| External SRT and VTT | `tv_core::media_policy::subtitles` (lumina's `subtitles`) |
| Image subtitles (PGS, VOBSUB, DVB) | listed, not selectable, the provider should burn them in |
| Chapters | FFmpeg chapters |
| HLS and DASH variants | FFmpeg programs, lumina's adaptive controller, a pin selects one |
| Aspect | `place_video` |
| Audio output | ALSA through `audio_out.rs`: `default` (the sound server on a desktop), a PipeWire node, or `plughw` on the kiosk image, see [audio.md](audio.md) |
| Jellyfin quality | provider side, through transcode profiles |

macOS (VideoToolbox), Windows (Media Foundation) and Android (ExoPlayer) backends exist in lumina and are not exercised here.

The renderer converts BT.601 and BT.709 YUV, video and full range, to an 8 bit SDR target. HDR10 and HLG are tone mapped to SDR, see [hdr.md](hdr.md). There is no HDR output (not verified on hardware) and no audio passthrough.

## The overlay

`overlay.rs` holds the pure logic (keys, chip wrapping, scrub speed, chapter jumps), `controls.rs` maps it onto the player and the track, quality, speed and picture menus, and `overlay_view.rs` paints it: a frosted bar, the seek bar with chapter ticks and a time bubble.

Keys: any key shows the bar. Left and right scrub when the bar is idle and Select commits one seek. Up and down move between the seek bar and the chips, left and right move along the chips, Select acts. Back closes a menu, then the bar, then stops playback. The bar hides after 5 seconds, never while paused or in a menu, and reduced motion removes the fade. Chips wrap to more rows. The skip intro button, next episode card, buffering and stalled notices sit above the bar and move with it.

Pointer and touch: moving over the video shows the bar and the cursor stays hidden (`App::cursor_visible` is false while a video plays). Hovering a chip or row moves focus, a click acts, a click outside a menu closes it, a click on bare video toggles pause. Pressing or dragging the seek bar scrubs and releasing seeks, and touch does the same. Hit rectangles come from `overlay_view::paint` as `PlayerHits`, and `App::register_seek_bar` hands the bar to the input translator every frame.

Quality, recovery, stalls, skip intro and the next episode countdown live in `Playback` (`playback.rs`), tested against a fake backend.

Every overlay state is a scene in `scenes::PLAYER_SCENES` with a 15 track list in English, CJK and Arabic, 30 chapters with long names and a 120 character title. `tests/stress_layout.rs` checks all of them at the eight window sizes.

## Player keys

Every key goes through `winit_keys::key_name_physical` and the shared input router, the same path as the window. A key on a non Latin layout falls back to its physical position, so I still works there. The table is checked by `tests/player_key_path.rs`.

| Key | Action | Works with the bar hidden |
|---|---|---|
| I or the Info key | open or close the first info tab: Programme on a live channel with guide data, otherwise Playback | yes |
| Left, Right | seek (shows the bar), move in the bar and menus | yes |
| Up, Down | show the bar, move in the bar and menus | yes |
| Enter or Space | pause and show the bar, or select | yes |
| Esc, Backspace or right click | close the panel, then hide the bar, then stop | yes |
| Page Up, Page Down | next or previous channel on live TV | yes |
| F11 or Alt+Enter | fullscreen | yes |
| Ctrl+Q | quit | yes |

Mute, volume, subtitles, audio, speed and picture are chips in the bar and remote commands only. They have no desktop keyboard keys. The Info chip shows `Info (I)` while Accessibility key hints are on.

## Playback info

The bar has one Info chip, at its right end. It opens an info panel with tabs above the bar: Programme for a live channel (see [live-tv.md](live-tv.md)), Chapters for a file with chapters, and Playback always. The first tab opens first. Left and Right switch tabs (in Chapters they jump chapters, so Up from the first row reaches the tab strip), a click or tap on a tab opens it, and Back returns focus to the Info chip. `controls::info_tabs` lists the tabs.

The Info key or the keyboard I opens the first info tab and pressing it again closes it. On a live channel with guide data that is Programme; with no guide data (still loading, or none for the channel) the Programme tab is left out and it is Playback. `Controls::key_info_tab` is the one rule behind the key, the Info chip, a click on the programme card and the remote Info key. The Playback tab is a two column glass panel above the bar when the window is wide enough and one column when it is not (below half the design scale, so phones and small windows). It is at most 60 percent of the screen height, never wider than the window, scrolls with the focused row, the mouse wheel and touch drag (a scroll indicator shows on the right of each column), refreshes once a second and Back closes it. Moving the pointer over the rows only highlights them and never scrolls; the next key press follows the focus again. A value that does not fit ends in an ellipsis and the footer shows the full text of the focused row. Rows come from `playback_info::PlaybackInfo`, a pure model built from the provider report, the stream info, the colour info and a `PipelineReading` from the player. A row with no source says unknown, or is left out when it only makes sense with data (dropped frames, buffer, last 10 seconds).

| Section | Row | Where it comes from |
|---|---|---|
| Playback | Play mode, Video, Audio copied or re-encoded, Why, Container | `Provider::play_report` (Jellyfin and Emby read `/Sessions`: `PlayState.PlayMethod`, `TranscodingInfo`), else the stream info. Local folders report direct play, other providers report unknown. Reason codes such as `AudioCodecNotSupported` are shown as plain words. |
| Video | Codec with profile and level, Source, Decoded, Bitrate, Decoder, Tried, Decoder result or Why software, Frames, Playing at | Jellyfin media source for the source. The decoded size, current fps and late frames come from the lumina sync metrics. Dropped frames are counted from gaps in frame timestamps. The decoder is lumina's `decode_path()`: `hwmedia:nvidia on GPU 1` or `ffmpeg software`, with the `DecodePathReason` as Why software when no attempt list was planned. |
| HDR | Range, Handled as, Output, Why SDR, HDMI link, Verified | `ColourInfo`, `decide_hdr_output` and the `hdmi-state` file. HDR output is marked not verified on hardware, see [hdr.md](hdr.md). |
| Audio | Track, Language, Sample rate, Bitrate, Output, Passthrough, Downmix, Picked | The selected track and the ALSA device the audio thread opened. Everything is decoded to stereo PCM, so Passthrough always says not supported yet. Picked says why a different track than the default was chosen. |
| Subtitles | Track, Format, Drawn | Burned in by the server only when the server report lists the subtitle codec as a transcode reason. |
| Network | Source, Buffer, Last 10 s | The host only, never a path or token. Buffer is lumina's buffering percent. |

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
| Hardware decoders | `platform::hardware_decoders`: the hardware video decode entries of hwmedia's capability table (codec, profiles, maximum width and height). Unknown until probed, and an unknown list never warns |
| Measured rates | `platform::measurements_in`: finished benchmark runs on this box (decoder, hardware flag, source size, decoded fps). A run has no bit depth, so a measurement can raise TooSlow but cannot clear a missing decoder |
| Needed rate | The stream's own frame rate, capped by the display refresh rate. TooSlow needs a measured rate below 90 percent of it. This ratio only predicts whether a measured rate will keep up. The conformance suite does not use it: it counts dropped frames |
| Server | `QualityOptions::can_transcode` (Jellyfin and Emby: the user policy allows video transcoding) and the per source `allow_transcode` option |

The Details screen asks for this when it opens. If the outlook warns, a chip with an icon sits under the buttons: "This video has no hardware decoder on this box, playback may stutter." It is focusable and never blocks Play. With `allow_transcode` on and a server that can transcode, a second row `Play transcoded: HEVC 1920x1080` starts `Quality::stream_with("transcode:CODEC:WxH")`. The target is a codec the box decodes in hardware at 8 bit, no larger than the display or the decoder limit, stepped down until the measured rate is enough. Without the setting, or a server that cannot transcode, the chip says so and points to Settings, Sources. Nothing switches to transcode by itself.

The Jellyfin request for a transcode turns direct play and direct stream off, sends a device profile with the target codec and a `CodecProfiles` limit on width, height and `VideoBitDepth` 8, and fails when the server offers no transcode. A transcode option is refused when `allow_transcode` is off for that source.

The choice is kept per title for the session (`Env::choices`). The playback info panel shows it as an Outlook row under Play mode: the reason for the warning, or `Transcoded by your choice`. `allow_transcode` is a per source option in the provider list, default off, written through `Book::set_option` so a write that drops a source is refused.

Tests: the table and property tests in `outlook.rs`, `tests/playback_outlook.rs` (key path, Back, session choice, layout at 1280x720, 1920x1080, 3840x2160 and phone widths; set `TVBENCH_STILLS_DIR` to write the stills), the provider test in `tv-providers/tests/emby.rs`.

## Decoder fallback and failure wording

A decoder that fails before the first frame (start, a capability refusal, allocation) does not leave a dead player, and one failure does not give up hardware. `Playback` plans an ordered list of candidates when the stream starts (`decode_attempts::Attempts`, see [decode.md](decode.md)), pins the first one for this play (`Player::pin_decoder`, which opens only that device's hwmedia backend) and starts the url. On an error before the first frame, or no first frame within `stall_after_secs`, it records the reason, pins the next candidate and starts again at the same position, until every candidate is spent and software plays. A failed hardware candidate is remembered for the session per decoder, device, codec, profile and size class, so a zap or a seek does not retry it. Each new `play` clears the pin.

The playback info panel shows the winner in the Decoder row (`hwmedia nvidia on GPU 1`), then one `Tried ...` row per attempt with its plain reason (`Tried GPU 7 hwmedia nvidia: could not start: hwmedia nvidia on GPU 7 is not on this machine`), and a `Decoder result` row when software won after hardware was tried (`no hardware decoder could start: ...`). These rows show before the first frame. When software won after a hardware attempt, the `Decoder note` row keeps the older warning wording. The attempts go to the log at info level, one line per attempt and one `decoder result` line when software won after hardware was tried, and the decode path with lumina's reason is logged when the decoder opens. The benchmark run keeps the note in the json notes. A failure after the first frame is reported as before and a benchmark run still records `player_error`. lumina can still hand a hardware decoder over to software during playback (no frame for 48 packets); the Decoder row then reads `ffmpeg software` with that reason.

Failure text shown to a person goes through `play_failure::plain`: decoder names and the raw error chain are replaced by one sentence. The toast wraps to three lines inside the safe area, and `tests/toast_layout.rs` checks the longest known failure string at phone, 720p, 1080p and 4K widths.

`tests/playback_suite.rs` plays the fixture cuts with FFmpeg software forced, and a cut with hardware left on. `tests/real_decode_attempts.rs` (set `TVBENCH_REAL_DECODE=1`, and use `gpu-run` with one GPU) shows the fall through from a missing GPU to the visible one.

## Subtitles

Settings, Display has five subtitle rows: size (28 to 72 px), plate on or off, plate opacity, position above the bottom edge and delay in 0.1 s steps. Values are saved under the `subtitles` setting in `config.db` and copied into `Controls.prefs`, so a change shows on the next frame. External tracks the provider lists appear in the subtitle menu after the embedded ones and are fetched and parsed when picked.

## Trickplay

When the provider has a trickplay sheet for the item (Jellyfin `/Videos/{id}/Trickplay/{width}/{n}.jpg`), the time bubble shows the thumbnail for the scrub time, cropped from the tile sheet. Without one the bubble shows the time only.

## Audio output

The output, volume, mute and delay come from the settings in [audio.md](audio.md). Audio is decoded to 48 kHz stereo and written to ALSA. A 5.1 or 7.1 source plays downmixed to stereo, whatever the Speakers setting says, because lumina's FFmpeg audio decoder outputs at most two channels.

`audio_policy::choose_track` ranks tracks: language first, then a track that fits the sink channels without downmix, bitstream formats (TrueHD, DTS-HD) last, then the default flag. Tracks with no decoder and no passthrough are marked unavailable in the menu with the reason and are never picked. TrueHD with Atmos gives the 7.1 or 5.1 core, shown as `TrueHD (Atmos core)`. For Jellyfin direct play, when the default audio is TrueHD or DTS-HD the stream request carries the `AudioStreamIndex` of a playable track.

## Audio health

The Audio section of the playback info panel ends with health rows: audio buffer (what the ALSA device still has queued), underruns (ALSA reported an underrun on our PCM, counted when the device is real, not the null output), A/V drift (audio position against video PTS), CPU wait of the audio thread per second (`thread_clock`), and for live streams continuity counter errors per minute, the longest gap between audio PES packets, and the source peak against mean rate. `audio_health::AudioHealth::verdict` names the likely cause: starved of CPU, bursty source, stream errors, sink underrun, A/V drift, or video slower than the source rate. With `TVBENCH_TRACE_LOOP` set the same numbers go to the log every 5 seconds as `audio-health` lines. The thresholds come from the stream itself: a gap in the source or a CPU wait counts only when it is longer than the audio queued at the device, and A/V drift is judged against the usual lip sync tolerance (audio at most 45 ms early or 125 ms late), the only fixed numbers. The late and discontinuous buffer counts of the GStreamer sink pad no longer exist and read 0. The live source is tapped by `stream_tap` over its own HTTP connection for continuity errors, audio gaps and silence between reads. `cargo run --example audio_health_run -- <url> <seconds> [device]` plays a URL headless on the software renderer and prints the trace lines.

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

`crates/tv-app/Cargo.toml` pins lumina-video-core by git and commit, so a fresh clone builds with no override. lumina's own hwmedia pin is moved to the workspace hwmedia rev by a `[patch]` in the root `Cargo.toml`, so one hwmedia is built (`cargo tree -i hwmedia` lists one). To build against a local checkout, copy the example override (`/.cargo/config.toml` is ignored by git):

```sh
cp .cargo/config.toml.example .cargo/config.toml
```

All new crates are MIT, Apache-2.0 or similar. Symphonia is MPL-2.0, which is file level copyleft and fine for linking. No crate in the tree is GPL. FFmpeg is linked dynamically through `ffmpeg-next` (never its static `build` feature), so a user can swap the libraries. tvbench ships no FFmpeg of its own: the desktop build and the deb use the system FFmpeg. Debian's FFmpeg is built with `--enable-gpl` (`libavcodec license: GPL version 2 or later`), so the deb's codec coverage and licence come from Debian. An LGPL FFmpeg is lumina's `scripts/build-ffmpeg.sh` (FFmpeg 7.1, `--disable-gpl --disable-nonfree --disable-version3`). `scripts/check-no-gpl-ffmpeg.sh` fails CI when a GPL or nonfree FFmpeg option, a static FFmpeg build or a GPL codec package appears in the repo, and given a library directory it reads the licence string of `libavcodec` and `libavformat` there.

## Building

The desktop and direct-drm builds need the FFmpeg development libraries and ALSA:

```sh
sudo apt install libavformat-dev libavcodec-dev libswresample-dev libswscale-dev libavutil-dev libasound2-dev pkg-config clang
```

FFmpeg 7.1 (Debian 13) is what this was built and run against. The webOS and iOS builds have no lumina, FFmpeg or ALSA in their dependency graph: lumina, `ffmpeg-next` and `alsa` are optional dependencies enabled only by the `desktop` feature.

## Measuring playback

`cargo run --release --example playbench -p tv-app [filter]` generates 10 s clips with ffmpeg (HEVC and H.264 at 1920x1080, 3072x1632 and 3840x2160, plus a 7.1 clip), plays them through `LuminaPlayer` with a 60 Hz poll loop and prints delivered fps, dropped frames, `pull_frame`, `get_next_frame` and `import_frame` time per frame, the decoder and CPU use. It exits non zero when playback runs slower than real time or `pull_frame` has a p95 over 8 ms at 1080p.

Settings: `PLAYBENCH_ADAPTER` picks the wgpu adapter (default llvmpipe, or a PCI bus id), `PLAYBENCH_SECS` the seconds per clip, `PLAYBENCH_SINK` an ALSA device for real audio (default the null output), `PLAYBENCH_GOP` and `PLAYBENCH_LOG=lumina_video_core=debug`.

`cargo run --example playcheck -- <url> [seconds]` plays one url and prints, every second, the position, frames, fps, dropped frames, the decoder with its reason and the audio output, then the attempts. `radiocheck` does the same for an audio only url. `TVBENCH_DECODE=software` forces the software path for either.

### Time to sync after a resume

`scripts/resume-sync-pair.sh` makes a 20 s 25 fps clip with `scripts/make-resume-fixture.sh`, opens a PipeWire null sink of its own, plays the clip through `playcheck` from 10 s on the ALSA `default` device and prints `synced_ms`, the time from play to a position half a second past the resume point. The same check runs as `a_resumed_mkv_on_the_real_sink_path_is_in_sync_within_two_seconds` (real sink) and `a_resumed_25_fps_mkv_shows_frames_at_the_resume_point_within_two_seconds` (fake sink).

To measure it on your own file after an install, play a movie that resumes mid file and read the log:

```
grep -E "playback started|decode path|audio output|reject window start|offset rebase" ~/.config/tvbench/logs/tvbench.log
```

The time from the `playback started` line to the first `reject window start` that is not followed by more of them is the time to sync. A healthy start has no `offset rebase` line, at most one `reject window start` report per 5 s, and the `Audio clock` row in the playback info panel (`I`) shows the clock running with a device buffer of a few hundred ms. A device buffer near 11 s, or `samples_played=0` with `audio not started` lines, is the old stall.

## Checks on a Pi

```sh
ls /dev/video* /dev/dri
vulkaninfo | grep -i "VK_EXT_external_memory_dma_buf\|VK_EXT_image_drm_format_modifier"
RUST_LOG=tv_app=info,lumina_video_core=info tvbench 2>&1 | grep -i "decode path\|decoder attempt"
```

The last line shows which decoder played and why. Record the outcome in [status.md](status.md).

## Live tuner streams

A `tuner` channel gives the player one URL and `container = mpegts`: `rtsp://host:554/?src=1&freq=...&pids=...` for SAT>IP, the device's `/auto/v<channel>` HTTP address for an HDHomeRun, and a loopback `http://127.0.0.1:port/live.ts` that the app serves from `/dev/dvb` for a local card. The scan and guide code in `tv-providers::tuner` reads transport stream sections itself and never goes through the player.

FFmpeg demuxes MPEG-TS with several audio PIDs and lists them as tracks. DVB subtitles are image subtitles and so listed but not selectable, and teletext is not decoded. An `rtsp://` SAT>IP URL needs FFmpeg built with the RTSP demuxer (Debian's is). A minisatip channel uses the HTTP form `http://host:8875/?src=1&freq=...&pids=...`. A live BBC One NI HD stream from a minisatip box played at 45 fps with three audio PIDs; see [decode.md](decode.md) for the hardware to software hand over on a live join. The info panel shows Signal (lock, level, quality, polled from the provider every 2 seconds) and Zap time for a live channel, and Page Up and Page Down change channel.

## Audio only streams

`Player::start_audio_only` plays a stream with no video track (a satellite radio service). `CorePlayer` needs a video stream, so radio runs only the audio pipe (`radio_player.rs`) with its own clock: the position is the played audio, and the meter feeds the radio screen. See [live-tv.md](live-tv.md).
