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

Not implemented: the 10 bit scene target and the surface colour space request. The Settings row `HDR output: Auto, Off` exists and is saved in memory like the other display rows, and its hint reads the TV EDID. Not verified on hardware.

### Does the TV support HDR

`crates/tv-app/src/edid.rs` parses the CTA-861 HDR static metadata block from `/sys/class/drm/*HDMI*/edid`: supported EOTFs (SDR, traditional HDR gamma, PQ, HLG), static metadata type 1, and the desired max, frame average and min luminance. The unit test uses the EDID of a real HDR10 monitor (800 nit, PQ, no HLG), `crates/tv-app/tests/data/edid_hdr_monitor.hex`, taken from the public linuxhw EDID collection (a hardware dump, 256 bytes, no serial number is used by the parser). No TV EDID of the user's TV was available here.

### Route on the Pi 5 kiosk

Evidence from the wlroots sources (read at tags 0.19.0, 0.19.2, 0.19.3, 0.20.0 and 0.20.2):

- wlroots 0.19.x: `backend/drm` has no reference to `HDR_OUTPUT_METADATA` or the `Colorspace` property being written.
- wlroots 0.20.0 and later: `backend/drm/properties.c` knows both properties, `atomic.c` builds the `HDR_OUTPUT_METADATA` blob from the output image description, and `util.c` offers ST2084 PQ only when the EDID has a type 1 PQ block and BT.2020 only when the EDID colorimetry block allows it. The image description comes from the `wp_color_management_v1` protocol, so a client must create a surface image description (BT.2020 primaries, PQ transfer, mastering luminance) for the compositor to set the connector.
- The vc4 HDMI driver exposes the infoframe through the standard connector properties from kernel 6.12.

Decision: the route that can work with cage is cage built on wlroots 0.20 or later, with the launcher requesting a `wp_color_management_v1` image description on its surface. Whether the cage and wlroots versions in this image are new enough was not checked (the image was not rebuilt, as instructed). If they are older, the alternative is the launcher opening the DRM device itself as master and setting `Colorspace` and `HDR_OUTPUT_METADATA` with an atomic commit. Neither is implemented. The renderer also still needs an `Rgba16Float` or `Rgb10a2Unorm` scene target and a PQ encode pass for HDR content, which is not written.

### The link

`hdmi_link::choose_hdr_link` derives the format from the mode clock the kernel reports and the HDMI 2.0 limit of 600 MHz TMDS character rate. 10 bit RGB needs pixel clock times 10/8: 4K60 (594 MHz) needs 742.5 MHz and does not fit, so it takes YCbCr 4:2:2 (594 MHz, fits) and else 4:2:0 (inputs and sink capability from the EDID). 4K30 (297 MHz) and 1080p60 (148.5 MHz) stay RGB. The tests encode these numbers. The launcher does not yet act on the choice, it only reports it.

### On box checks (not verified on hardware)

1. `cat /run/tvbench/hdmi-state` and read the mode, `output_bpc` and `output_format` while an HDR clip plays. Expect 10 bpc and, at 4K60, YUV 4:2:2 or 4:2:0.
2. `modetest -M vc4 -c | grep -A3 -E 'Colorspace|HDR_OUTPUT_METADATA'` to see that the properties exist and their values.
3. `cat /sys/class/drm/card*-HDMI-A-*/edid | edid-decode | grep -A8 'HDR Static'` to see what the TV claims.
4. On the TV info screen, play `tests/data/hdr10.mp4` and look for an HDR10 indicator. Until the output path exists the TV will show SDR, which is the expected result today.
5. Report the result so it can be recorded in status.md.

