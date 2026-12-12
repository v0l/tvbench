# webOS play path

How tvbench plays video and audio on an LG webOS TV. Part of [webos.md](webos.md). Video and audio on the TV are UNTRIED: the code is tested with the hwmedia fake backend only.

## Choice

Two ways to show video on the TV were weighed.

| | Presented NDL video | V4L2 frames into a wgpu texture |
|---|---|---|
| Who decodes and shows | the TV, on its own plane under the app window | the kernel decoder, the app copies each frame into a GLES texture |
| Picture engine, HDR, Dolby Vision | the TV's own, as for a built in app | none, the app composites and tone maps |
| Audio | presented, the TV can pass it through | PCM only |
| Cost | no copies | NM12 upload per frame, unmeasured at 1080p and 4K |
| State | plays a Jellyfin H.264 movie on the C4 inside the installed app | decode is bit exact with the two plane NM12 format (hwmedia 2274, merged), no window involved |

Chosen: presented NDL video first, because it keeps the TV's picture engine and passthrough and costs no copies. The V4L2 frames path stays the fallback and is not built yet. The pinned lumina player is FFmpeg and hwmedia on desktop Linux; it is not built for webOS, which keeps FFmpeg out of the TV binary (its FFmpeg series is an open pull request), so tvbench has its own `PresentedPlayer` and does not wait for it.

## Code

- `presented_player.rs`: `PresentedPlayer` implements the app's `Player` trait over any hwmedia `Backend`. It opens one presented video decoder with `PresentTarget::Layer { window, x, y, width, height }` and one presented audio decoder with the default target, feeds `Chunk`s from a demuxer, and maps `Started`, `FirstFramePresented` and `Ended` to the playback events. Position starts at the first presented picture, and the session ends once video and audio both ended. Seek is a demuxer seek plus `reset` on both decoders. Changing the audio track opens a new audio decoder.
- `demux.rs`: the `Demuxer` and `DemuxOpener` traits. `ContainerOpener` is the build's opener: it sniffs the first bytes and hands the source to a pure Rust demuxer, with no FFmpeg and no GStreamer. `NoDemuxer` remains as the refusing opener for builds without one. The lumina FFmpeg series is not used.
- `demux/ts.rs`: MPEG-TS (the SAT>IP live case). Reads the PAT and PMT, then H.264 and HEVC video and MP2, AAC (ADTS, cut into frames) and AC3 or EAC3 audio, with languages from the PMT. Starts at the first key frame, so a stream joined mid way works. Duration and seek come from the PTS at the head and the tail of a file, by byte position; a live stream has neither and seek does nothing. Bounded: a PES over 8 MB is dropped and the packet queue holds at most 4096 entries.
- `demux/mp4.rs`: MP4 with H.264 or HEVC and AAC, AC3 or EAC3. Reads the movie index only (limit 24 MB) and then one sample at a time through a 512 KB read ahead. Length prefixed samples become Annex B with the parameter sets in front of every key frame. Seek goes to the key frame at or before the target.
- `demux/mkv.rs`: Matroska with the same codecs. Reads the header elements, the cues for seek, and walks clusters block by block.
- `demux/source.rs`: where bytes come from: a file, an http server with range requests (1 MB window, so Jellyfin direct play reads what it needs), or a plain http stream that cannot go backwards.
- `demux/es.rs`: the elementary stream readers: Annex B splitting, the H.264 and HEVC sequence parameter sets for size and bit depth, ADTS, MPEG audio and AC3 headers.
- Video codecs other than H.264 and HEVC are refused with a message naming the codec.
- Memory: nothing the file says sizes an allocation or a loop. The MP4 index is limited to 24 MB, a track to that many bytes divided by the size of one sample entry (about 1.1 million samples), a file to twice that, and the stts, ctts, stsz and chunk tables must all agree with the sample count or the file is refused. Matroska header sections are limited to 8 MB, blocks to 16 MB, tracks to 64 and cue points to 200000, and a file that yields nothing within 48 MB of scanning is refused. A transport stream keeps at most 16 streams, 4 MB per PES and 16 MB of queued packets. Each demuxer states its total as `MEMORY_BUDGET` and the hostile input tests hold it to that.
- AC3 and EAC3 frames are cut by their own length field and given a timestamp each. HEVC with AC3 and H.264 with EAC3 are covered end to end in all three containers by small invented fixtures made with ffmpeg on the build machine (`synth_hevc_ac3.*`, `synth_h264_eac3.*`). DTS, TrueHD, Atmos and AV1 are not read and are refused.
- Video window: the webOS window gives the player an `ExportedPlane` (a `VideoPlane`). On the first video open it calls `SDL_webOSCreateExportedWindow` on the app's own SDL, hands the id to `NDL_DirectMediaSetWindowId` before NDL starts, and on every open and rectangle change calls `SDL_webOSSetExportedWindow` with the video size and the fit rectangle, then `NDL_DirectMediaSetAppState` foreground. The player passes that id to hwmedia, so hwmedia never makes its own SDL window. Its own hidden window took the app's card on the TV: the load failed and the OS closed the app. Without a window the start is refused with a plain message.
- The webOS window creates the player with `presented_player::webos_player` over the real NDL backend and hands it to `App::use_presented`, so every play goes through it. When the TV is absent or lacks the codec the start is refused with the plain message. Back stops the player through the normal playback stop, and a new start closes the old stream first.
- `video_hole.rs`: a video layer for the renderer that clears the video rectangle to transparent black with no blending. The renderer draws it first, so the UI drawn after it keeps its own alpha over the hole, and a panel or menu over the video is drawn on top while the picture stays under. The surface needs a premultiplied or post multiplied alpha mode for the compositor to show the plane, so the window backend has to pick that mode and log the modes it was offered. UNTRIED.
- The rectangle is the player's fit rectangle: the video aspect fitted and centred in the window (`Fill` and `Stretch` take the whole window). `App::tick_playback` calls `set_video_rect` every tick, which calls `set_target` only when the rectangle changed, so a resize or an aspect change moves the layer.
- Capability check: `audio_route::audio_route` decides per stream. Video must be presented by the TV (H.264 and HEVC). Audio the TV table presents (Opus on the C4) stays on the TV. AAC, AC3, EAC3, MP2 and MP3, which the C4 table lacks, are decoded in the app and played through the PCM sink. DTS, TrueHD, Atmos and anything else are refused with a message naming the codec. Without an audio output (any build that does not call `with_audio_sink`) a codec the TV lacks is refused naming the codec.
- App audio: `soft_audio.rs` holds the decoders (rusty_aac for AAC LC and HE-AAC up to 7.1, symphonia-bundle-mp3 for MP1 to MP3, filmcraft-ac3 for AC3 and the independent substream 0 of EAC3), a stereo downmix and a linear resampler. `app_audio.rs` owns the queue of at most 600 ms, the audio clock and the underrun count. `pcm_sink.rs` opens PulseAudio through `libpulse-simple.so.0` loaded at run time, and falls back to ALSA `default` then `plughw:0,0` through `libasound.so.2`, both loaded with `dlopen`, so nothing new is linked. Output is 16 bit, 48 kHz, stereo, with a 250 ms buffer.
- Clock: when the app decodes the audio, the audio position (frames written minus the sink's own delay report) is the master clock. `position()` follows it, a video packet more than 100 ms ahead of the clock waits, one more than 120 ms behind is dropped and the picture resumes at the next key frame. The resampler ratio is nudged by at most 0.5 percent from the queue fill, so a source clock that differs from the sink clock is absorbed over hours. An underrun logs once per gap. Radio (audio only) plays with no video decoder opened.
- Autoplay hook: a line `seconds url http://host/file.mp4` in `autoplay.txt` plays that URL through the normal player path and reports the audio counters every 5 seconds. Lines for channel names are unchanged.
- The Playback info panel adds `Audio: decoded by the app (AAC), output PulseAudio 48000 Hz stereo` when the app decodes.
- Info panel: the Decoder row reads `Presented by the TV, <codec> <size>`, the fps rows are not shown, and a Picture row says deinterlacing and scaling are left to the TV and app subtitles are off. Subtitles and the deinterlacer are off on this path.

## Tests

`tests/presented_player.rs` uses the hwmedia `FakeBackend` with presented entries: start, first presented, ended, seek and reset, the layer follows a resize at 3840x2160, 1920x1080 and 390x844, a codec the table lacks is refused, the hole is transparent and equals the video rectangle at those three sizes, and the info panel rows and the panel drawn over the hole. It also plays the repo's own small MP4 through the real demuxer: open, first frame, seek, audio track switch, stop and zapping 20 times. `tests/demux_containers.rs` builds a transport stream and a Matroska file from that MP4 and checks all three containers, range requests against a local server, mid stream joins and seeks. `tests/demux_codecs.rs` opens the invented HEVC with AC3 and H.264 with EAC3 files in all three containers. `tests/demux_hostile.rs` is a table of hostile files made from the clip (sample counts of 0xFFFFFFFF, runs and tables that disagree, box sizes of 0, 1 and smaller than the header, a movie index larger than the file, unknown and huge Matroska sizes, clusters nested 10000 deep, a PES with no end, adaptation fields past the packet, an endless live stream with no tables), each of which must come back with a message or a bounded result inside a time limit, with a counting allocator holding the peak, and resident memory read from `/proc/self/statm`, under the demuxer's `MEMORY_BUDGET`. It also damages 2000 random bytes of the clip per container with a fixed seed and checks the same. These run well under a minute. Breaking the rectangle follow or the Ended mapping fails tests.

## First run on the TV

Needs the owner's go. Nothing is written outside the app's own folder.

A Jellyfin H.264 movie plays with picture on the C4 through this path. Satellite, HEVC, seek and the info panel over the picture are not yet checked on the TV.

The webos build has an autoplay hook for this run: a file `autoplay.txt` in the config directory (`/media/developer/tvbench/config`) with lines `seconds service name` tunes each service in turn and logs `autoplay` lines every 5 seconds with the phase, decoder and frame rate. It is compiled only into the webos binary and does nothing without the file.

1. Run the hwmedia conformance on the TV first: hwmedia `tv_check` as in its `docs/webos.md`, steps `window`, `video`, `audio`, `both`, and `conformance::run_presented` with the NDL backend.
2. Install the ipk with `scripts/webos-install.sh`, start it with `ares-launch org.tvbench.app`, then read `logs/tvbench.log` in the config directory: the `presented:` lines (opened, started, first presented, ended, set_target) and any `failed:` line.
3. Look and listen: a picture inside the hole, the UI and info panel on top of it, sound, seek, and a resize by switching the aspect.
4. Remove with `scripts/webos-remove.sh`.
