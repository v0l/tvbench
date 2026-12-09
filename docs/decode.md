# Decode path on the Pi 5

How a decoded frame gets from the Pi 5's HEVC decoder to the app, and what the measurements say. Hardware results are in [status.md](status.md). How a rendered frame reaches the TV is in [display.md](display.md).

## The path today

The pinned player builds `uridecodebin3`, `queue2`, `videoconvert`, `appsink` (NV12). `vapostproc` does not exist on a Pi, so the zero copy DMABuf pipeline is refused and the CPU copy pipeline runs. The Pi's `v4l2slh265dec` outputs NV12_128C8 (8 bit) or NV12_10LE32_128C8 (10 bit), tiled formats. `videoconvert` untiles them into NV12 on the CPU, and the app uploads that to wgpu. `videoconvert` runs on one thread by default, and that thread is the limit.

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
