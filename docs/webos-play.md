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
| State | `NDL_DirectMediaLoad` still crashes inside a registered app, so UNPROVEN | decode is bit exact with the two plane NM12 format (hwmedia 2274, merged), no window involved |

Chosen: presented NDL video first, because it keeps the TV's picture engine and passthrough and costs no copies. The V4L2 frames path stays the fallback and is not built yet. The pinned lumina player is GStreamer and has no FFmpeg or hwmedia path (its FFmpeg series is an open pull request), so tvbench has its own `PresentedPlayer` and does not wait for it.

## Code

- `presented_player.rs`: `PresentedPlayer` implements the app's `Player` trait over any hwmedia `Backend`. It opens one presented video decoder with `PresentTarget::Layer { window, x, y, width, height }` and one presented audio decoder with the default target, feeds `Chunk`s from a demuxer, and maps `Started`, `FirstFramePresented` and `Ended` to the playback events. Position starts at the first presented picture, and the session ends once video and audio both ended. Seek is a demuxer seek plus `reset` on both decoders. Changing the audio track opens a new audio decoder.
- `demux.rs`: the `Demuxer` and `DemuxOpener` traits. The build has `NoDemuxer`, which refuses with a plain message. The FFmpeg demuxer (LGPL build, no GPL) is the next step and is where the lumina FFmpeg series fits when it is merged.
- `video_hole.rs`: a video layer for the renderer that clears the video rectangle to transparent black with no blending. The renderer draws it first, so the UI drawn after it keeps its own alpha over the hole, and a panel or menu over the video is drawn on top while the picture stays under. The surface needs a premultiplied or post multiplied alpha mode for the compositor to show the plane, so the window backend has to pick that mode and log the modes it was offered. UNTRIED.
- The rectangle is the player's fit rectangle: the video aspect fitted and centred in the window (`Fill` and `Stretch` take the whole window). `App::tick_playback` calls `set_video_rect` every tick, which calls `set_target` only when the rectangle changed, so a resize or an aspect change moves the layer.
- Capability check: before opening anything the player asks the backend table `can_present` for the video codec and the selected audio codec. A codec the TV lacks refuses the start with a message naming the codec. There is no software fallback on this path.
- Info panel: the Decoder row reads `Presented by the TV, <codec> <size>`, the fps rows are not shown, and a Picture row says deinterlacing and scaling are left to the TV and app subtitles are off. Subtitles and the deinterlacer are off on this path.

## Tests

`tests/presented_player.rs` uses the hwmedia `FakeBackend` with presented entries: start, first presented, ended, seek and reset, the layer follows a resize at 3840x2160, 1920x1080 and 390x844, a codec the table lacks is refused, the hole is transparent and equals the video rectangle at those three sizes, and the info panel rows and the panel drawn over the hole. Breaking the rectangle follow or the Ended mapping fails tests.

## First run on the TV

Needs the owner's go. Nothing is written outside the app's own folder.

1. Run the hwmedia conformance on the TV first: hwmedia `tv_check` as in its `docs/webos.md`, steps `window`, `video`, `audio`, `both`, and `conformance::run_presented` with the NDL backend.
2. Install the ipk with `scripts/webos-install.sh`, start it with `ares-launch org.tvbench.app`, then read `webos.log` in the config directory: the `presented:` lines (opened, started, first presented, ended, set_target) and any `failed:` line.
3. Look and listen: a picture inside the hole, the UI and info panel on top of it, sound, seek, and a resize by switching the aspect.
4. Remove with `scripts/webos-remove.sh`.
