# Decode path

How a decoded frame gets from a decoder to the app, how the decoder and device are chosen, and what the measurements say. Hardware results are in [status.md](status.md). How a rendered frame reaches the TV is in [display.md](display.md).

## The path

`lumina-video-core` (pinned in `crates/tv-app/Cargo.toml`) has no GStreamer. On Linux it plays through:

1. FFmpeg libavformat as the demuxer for every container (MKV, MP4, MPEG-TS, HLS and the rest), opened by `MediaVideoDecoder` on a `tvbench-open` thread.
2. A video decoder picked per stream: a hardware provider when it accepts the stream, else FFmpeg libavcodec in software. tvbench builds the providers itself (`decoder_probe::providers`), one hwmedia backend per device, so the choice of device is ours.
3. The decoded frame as CPU NV12 (hwmedia) or planar YUV (FFmpeg), uploaded by `gpu_video::VideoRenderer::import_frame` into the renderer's own wgpu device.
4. Audio decoded by FFmpeg (`MediaAudioDecoder`) on the `tvbench-audio` thread into tvbench's own ALSA output, see [player.md](player.md).

`decode_path()` on the player says which path won and why (`DecodePathInfo`: `Hardware { backend }` or `Software` with a `DecodePathReason`). The playback info panel shows it.

What the hwmedia route takes today, from lumina's `hwmedia_video.rs`: H.264 and HEVC, 8 bit on every backend and 10 bit (HDR10, HLG) on Linux, where NVDEC returns P010 and lumina uploads it as 16 bit planes. A GPU without 16 bit textures refuses 10 bit hardware with `gpu has no 16 bit textures` and the stream plays in software. MPEG-2, VP9 and AV1 go to FFmpeg software with the reason `hwmedia route plays H.264 and HEVC, not mpeg2video`. Frames are copied to CPU.

lumina hands a hardware decoder over to software during playback when it returns no frame for 48 packets (3 times the H.264 DPB). A live H.264 stream joined mid GOP can hit that before the first key frame, and the reason then reads `hardware failed while playing: no frame after 48 packets`.

## Choosing the decoder and device

The candidate list lives in `decode_attempts.rs` and names no decoder framework: a `DecodeCandidate` is a backend, an optional device, a hardware flag and a rank. The adapter is `decoder_probe.rs`:

| Function | Does |
|---|---|
| `devices` | every NVIDIA GPU from `/proc/driver/nvidia/gpus` (bus id order, labelled `GPU N` by that order) and every `/dev/dri/renderD*` node whose driver is not `nvidia` (the NVIDIA VA driver is not a decoder) |
| `options_for` | one `hwmedia nvidia` or `hwmedia vaapi` candidate per device, `ffmpeg software` last, and the free memory per GPU from NVML (`gpu_memory.rs`) keyed by the physical GPU |
| `pin_of`, `open_pinned` | a pinned candidate opens only that device's hwmedia backend (`NvidiaBackend::probe_device` by PCI bus id, `VaapiBackend::probe_node`) with lumina's software fallback off, so a refusal or an open failure comes back as an error and `Playback` moves to the next candidate. The software candidate opens with hardware off |

Each hwmedia provider is wrapped by `Recording`, which keeps every `supports` and `open` result for the panel and remembers a failed (device, codec, size, bit depth) for the session. Backends are probed once per device and kept.

Order: software last. Hardware first by whether the device reports at least the memory estimate free, then by most free memory, then by rank (NVIDIA before VA). A display device is not special. A device with no memory report sorts by rank only. A GPU that `CUDA_VISIBLE_DEVICES` hides has no memory report and fails to open with `no NVIDIA device matches pci ...`, so the list falls through to the next one.

Memory estimate for a stream: `surface bytes x (DPB frames + 1)`.

| Part | Value |
|---|---|
| surface bytes | width x height x 3 / 2, times 2 when the bit depth is above 8 |
| DPB frames, HEVC | from the level's maximum luma picture size `MaxLumaPs` (the level is read from the stream, else the smallest level that fits the picture): 6 when the picture is above three quarters of it, 8 above half, 12 above a quarter, else 16 |
| DPB frames, H.264 | `MaxDpbMbs` of the level divided by the macroblocks of the picture, at most 16 |
| DPB frames, AV1 and VP9 | 8 |

For a 3840x1604 10 bit HEVC stream at level 5.1 that is 18.5 MB per surface and 9 surfaces, about 0.2 GB. The number is a floor for ordering, not a promise: a device that reports less free than the estimate goes after one that reports enough, and the real driver answer (out of memory) is the final word.

Failures are remembered for the session in `FailureMemory`. An out of memory failure is forgotten when the device later reports more free memory than at the failure and at least the estimate. Others stay until the app restarts. Software failures are not remembered.

`TVBENCH_DECODE=software` forces the FFmpeg software path for every play (`decoder_probe::software_forced`).

## Interlaced output

Both routes hand over woven frames for an interlaced stream: neither NVDEC through hwmedia nor FFmpeg deinterlaces. `colour_probe` reads the first decoded frame's interlace and field order flags, and the GPU filter does the rest, see [video.md](video.md).

## Measured on the desktop

RTX PRO 6000, GPU1 only, software renderer, null audio output, `playcheck` example (12 s at the source rate, 3 rounds each, load 13 to 24 on 48 threads):

| Clip | Path | fps | dropped | process CPU percent | first frame ms |
|---|---|---|---|---|---|
| 1080p H.264 24 fps | hwmedia nvidia on GPU 1 | 23.8 to 23.9 | 0 | 67 to 70 | 1750 to 1840 |
| 1080p H.264 24 fps | ffmpeg software | 24.0 to 24.2 | 0 | 13 | 34 |
| 3840x1600 HEVC 8 bit 24 fps | hwmedia nvidia on GPU 1 | 23.7 to 23.8 | 0 | 72 to 76 | 1720 to 4010 |
| 3840x1600 HEVC 8 bit 24 fps | ffmpeg software | 23.5 to 23.8 | 0 | 36 to 42 | 51 to 69 |

Both hold the source rate. The hwmedia open costs 1.7 to 4 s of CUDA setup, and its CPU use is the NVDEC download to host and the NV12 plane copies; zero copy (CUDA or DMABuf import into wgpu) is the change that removes them, and it is in hwmedia and lumina, not here.

A 3840x1604 HDR10 Main 10 HEVC file plays in software (10 bit) at 24 fps with no drops for 13 s and fell to 4 to 10 fps when the host CPU was busy.

## Pi 5

The Pi 5 decodes HEVC through the stateless V4L2 driver. hwmedia has a `v4l2` backend, and lumina's route has not been run on a Pi; the numbers measured on the earlier GStreamer path are in git history. Not measured with this path: `status.md` keeps the Pi rows marked until a run.
