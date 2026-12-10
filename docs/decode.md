# Decode path on the Pi 5

How a decoded frame gets from the Pi 5's HEVC decoder to the app, and what the measurements say. Hardware results are in [status.md](status.md). How a rendered frame reaches the TV is in [display.md](display.md).

## The path today

The pinned player builds `uridecodebin3`, `queue2`, `videoconvert`, `appsink` (NV12). `vapostproc` does not exist on a Pi, so the zero copy DMABuf pipeline is refused and the CPU copy pipeline runs. The Pi's `v4l2slh265dec` outputs NV12_128C8 (8 bit) or NV12_10LE32_128C8 (10 bit), tiled formats. `videoconvert` untiles them into NV12 on the CPU, and the app uploads that to wgpu. `videoconvert` runs on one thread by default, and that thread is the limit.

## Choosing the decoder and device

The candidate list lives in `decode_attempts.rs` and names no decoder framework: a `DecodeCandidate` is a backend, an optional device, a hardware flag and a rank. The adapter for the current player is `decoder_probe::candidates_for` and `decoder_probe::pin`, which read the GStreamer registry and pin one factory by ranking the other hardware decoders at none until the next pin or the next `play`. CUDA devices come from NVML (`gpu_memory.rs`, loaded at run time) and each device after the first is its own GStreamer factory (`nvh265device1dec` for device 1), so a pin selects the device without a property. VA decoders are listed per render node.

Order: software last. Hardware first by whether the device reports at least the memory estimate free, then by most free memory, then by decoder rank. A display device is not special. A device with no memory report sorts by rank only.

Memory estimate for a stream: `surface bytes x (DPB frames + 1)`.

| Part | Value |
|---|---|
| surface bytes | width x height x 3 / 2, times 2 when the bit depth is above 8 |
| DPB frames, HEVC | from the level's maximum luma picture size `MaxLumaPs` (the level is read from the stream, else the smallest level that fits the picture): 6 when the picture is above three quarters of it, 8 above half, 12 above a quarter, else 16 |
| DPB frames, H.264 | `MaxDpbMbs` of the level divided by the macroblocks of the picture, at most 16 |
| DPB frames, AV1 and VP9 | 8 |

For a 3840x1604 10 bit HEVC stream at level 5.1 that is 18.5 MB per surface and 9 surfaces, about 0.2 GB. The number is a floor for ordering, not a promise: a device that reports less free than the estimate goes after one that reports enough, and the real driver answer (out of memory) is the final word.

Failures are remembered for the session in `FailureMemory`. An out of memory failure is forgotten when the device later reports more free memory than at the failure and at least the estimate. Others stay until the app restarts. Software failures are not remembered.

The pinned player has no per pipeline device option, so the adapter relies on the per device factories nvcodec registers. A player that is not built on GStreamer replaces only `decoder_probe.rs` and `gpu_memory.rs`.

## Interlaced output

The decoders here hand over frames, interlaced ones as woven frames (`interlace-mode=interleaved` or `mixed`). NVDEC through `nvh264dec` and the software decoders do not deinterlace. When the output caps say `progressive` for a stream flagged interlaced, a decoder (VA-API, V4L2) already did it and the GPU filter stays off. See [video.md](video.md).

## Converter threads, measured on a Pi 5 (4 cores)

`gst-launch-1.0 filesrc ! matroskademux ! h265parse ! v4l2slh265dec ! videoconvert n-threads=N ! video/x-raw,format=NV12 ! fakesink sync=false`, 240 frames of the 4K cuts:

| n-threads | HEVC 8 bit 4K fps | HEVC 10 bit 4K fps |
|---|---|---|
| 1 | 11 | 6 |
| 2 | 20 | 12 |
| 3 | 27 | 16 |
| 4 | 32 | 20 |

The app with the one line change below, headless suite, 12 s per cut: 19.6 fps (8 bit) and 12.0 fps (10 bit) against 24. The app also renders, uploads the frame and runs audio, so it sits below the pure pipeline numbers. The four converter threads use about 85 percent of each core.

Software decode on the same box (`GST_PLUGIN_FEATURE_RANK=v4l2slh265dec:0`, `avdec_h265`, converter with 4 threads in the app): 23.5 fps for 8 bit 4K (passes) and 17.5 fps for 10 bit 4K (fails). On this path software HEVC beats the hardware decoder, because the hardware output costs a CPU untile of every frame.

## The ceiling and its cause

With a CPU converter the 10 bit 4K cut cannot reach 24 fps on four cores, hardware or software decoder. The fix that removes the cost is to keep the frame in the decoder's DMABuf and import it into wgpu without a CPU copy (the `video/x-raw(memory:DMABuf)` caps of `v4l2slh265dec`), which needs a change in the player. The Pi 5 has no `v4l2convert`: `/sys/class/video4linux` lists `rpi-hevc-dec` and the `pispbe` ISP nodes only.

## One line change in the pinned player

In `crates/lumina-video-core/src/linux_video.rs`, `cpu_copy_pipeline`, the line `gst::ElementFactory::make("videoconvert")` gets `.property("n-threads", 4u32)`. Setting it from the app side does not take effect: a wrapper element that set the property on a `videoconvert` made by name was created and configured, but the player's own pipeline did not run on four threads. The one line change in a local copy of the crate, used as a `[patch]` path override, did.

Upstream issue text: the CPU copy pipeline creates `videoconvert` with its default of one thread. On the Pi 5 the hardware decoder's tiled output makes that thread the bottleneck at 4K (11 fps for 8 bit, 6 fps for 10 bit). Please set `n-threads` to the core count, capped at 4.

The override is not committed. Build with `cargo build --config 'patch."https://github.com/lumina-video/lumina-video.git".lumina-video-core.path="<local copy>/crates/lumina-video-core"'`.
