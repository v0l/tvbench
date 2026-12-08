# HDR

HDR output on a real TV is not verified on hardware. Everything below that touches a display is checked in software only.

## Reading the stream colour

`tv_core::colour::ColourInfo` carries the range (SDR, HDR10, HDR10+, HLG, Dolby Vision variants), the mastering display and the content light level. Providers fill `Stream.colour`, `StreamInfo.colour` and `MediaItem.colour`. Jellyfin reads `VideoRangeType` per video stream. A transcode does not claim the source range. When the provider gives nothing, `colour_probe` reads the GStreamer caps (`colorimetry`, `mastering-display-info`, `content-light-level`) before playback. The Details meta line shows a badge only when the source is HDR, named by what it is.

## Tone mapping to SDR

The video pass in `crates/tv-render/src/shaders/tonemap.wgsl` handles NV12 frames with a PQ or HLG source:

1. YCbCr to BT.2020 non linear, with bilinear chroma.
2. PQ (SMPTE ST 2084) EOTF, or the BT.2100 HLG inverse OETF with the OOTF (system gamma 1.2, 1000 nit nominal peak, 75 percent signal is 203 nits).
3. BT.2390 EETF on luminance, source peak from the content light level, else the mastering display, else 1000 nits. Target white is 203 nits (BT.2408).
4. BT.2020 to BT.709 primaries, sRGB encoding.

`crates/tv-render/src/tonemap.rs` holds the same formulas generic over `f32` and `f64`.

## Tolerance

The GPU output is compared with the `f64` reference. The allowed error is half an 8 bit step (output rounding) plus the largest difference measured between the `f32` and `f64` implementations of the same formulas on the same pixels, printed by `crates/tv-render/tests/tonemap.rs`. The measured spread is about 0.09 code units on ramps and 0.11 on the HDR10 clip.

## Test media

`crates/tv-app/tests/data/hdr10.mp4` and `hlg.mp4` are 1 second, 320x180 clips generated here from ffmpeg `smptehdbars` (no third party content, no licence needed). Golden NV12 frames and the tone mapped PNG are in `crates/tv-render/tests/golden`. The before and after still is `media/hdr10-before-after.png`: left is the old BT.709 conversion, right is tone mapped.

![HDR10 before and after](media/hdr10-before-after.png)

## HDR output

Not implemented yet: the 10 bit scene target, the connector properties and the Auto or Off setting. Not verified on hardware.
