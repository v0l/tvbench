# HDR

Status: HDR output to a real TV is not verified on hardware. Everything that touches a display is checked in software only (lavapipe, fake DRM device, a real HDR monitor EDID).

## Reading the stream colour

`tv_core::colour::ColourInfo` carries the range (SDR, HDR10, HDR10+, HLG, Dolby Vision variants), the mastering display and the content light level. Providers fill `Stream.colour`, `StreamInfo.colour` and `MediaItem.colour`. Jellyfin reads `VideoRangeType` per video stream, and a transcode does not claim the source range. When a provider gives nothing, `colour_probe` reads the GStreamer caps (`colorimetry`, `mastering-display-info`, `content-light-level`). The Details meta line shows a badge only when the source is HDR, named by what it is.

## Two paths

`tv_core::hdr::decide_hdr_output` picks per frame. HDR output needs all of: the setting is Auto, the content is HDR10 or HLG, the TV EDID reports PQ and static metadata type 1, and `choose_hdr_link` finds a link that carries 10 bit. Anything else tone maps to SDR. Dolby Vision is covered in [dolby-vision.md](dolby-vision.md): profile 5 and 8.2 are mapped with the RPU and then follow the same decision as HDR10.

### SDR path

`shaders/tonemap_sdr.wgsl` into the 8 bit scene target: YCbCr to BT.2020 non linear with bilinear chroma, PQ EOTF or the BT.2100 HLG inverse OETF with the OOTF (system gamma 1.2, 1000 nit nominal peak, 75 percent signal is 203 nits), the BT.2390 EETF on luminance (source peak from content light level, else mastering display, else 1000 nits, target white 203 nits per BT.2408), BT.2020 to BT.709, sRGB. For SDR content nothing changed: `tests/sdr_identity.rs` pins the showcase frame by hash.

### HDR path

The video pass writes linear BT.2020 into an `Rgba16Float` target (`tonemap_hdr.wgsl`, 1.0 is 203 nits, BT.2390 only when the display peak is below the source peak). The UI renders as before into the 8 bit target. `HdrComposer` then converts UI sRGB to linear BT.2020, composites it over the video in linear light, and encodes ST 2084 into an `Rgb10a2Unorm` target. Float is used for the video because linear light above 1.0 does not fit 10 bit unorm. The final target is 10 bit because that is what the link carries.

## Proof and tolerances

CPU references of the same formulas are in `crates/tv-render/src/tonemap.rs`, generic over f32 and f64. The GPU result on lavapipe is compared with the f64 reference.

SDR path: tolerance is half an 8 bit step plus the largest f32 versus f64 difference measured on the same pixels (0.09 on ramps, 0.11 on the HDR10 clip, 0.005 on HLG). Worst GPU error: 0.55 on the HDR10 clip and 0.50 on the HLG clip. Three runs give the same numbers to every digit because lavapipe is deterministic. The margin on HLG is thin because the error there is the rounding itself: the mean is 0.25 codes, uniform rounding. No LUT or approximation is in the allowed value, the shader uses `pow` and `exp`.

HDR path (`tests/hdr_output.rs`), in 10 bit codes, tolerance = store bound + f32 vs f64 spread + f16 intermediate:

- Store bound 1.0 code. Measured in `tests/store_quantiser.rs`: lavapipe does not pick the nearest code when packing `Rgb10a2Unorm`, it lands within one code of the exact value (below it for fractions under half). The test fails if that bound is exceeded.
- f32 vs f64 spread: 0.006 to 0.009 codes, measured on the same inputs.
- f16 intermediate: the video target is half float, so the CPU reference rounds linear values to 11 significant bits and the difference is measured: 0.046 (HLG ramp), 0.048 (PQ ramp), 0.053 (HDR10 clip), 0.175 (HLG clip).
- Worst GPU error: 0.84 to 0.99 codes against tolerances of 1.05 to 1.18.

UI compositing over video is tested at a translucent pixel against the same chain, and a pixel outside the UI against the video only.

Test clips are 1 second, 320x180, generated with ffmpeg `smptehdbars` (no third party content): `crates/tv-app/tests/data/hdr10.mp4`, `hlg.mp4`, golden NV12 frames in `crates/tv-render/tests/golden`.

Stills: ![SDR tone map before and after](media/hdr10-before-after.png) is the old BT.709 conversion (left) against the tone map (right). ![HDR output](media/hdr10-output-signal.png) is the SDR tone map (left) against the 10 bit PQ signal the TV would receive (right, top 8 bits per channel). The PQ signal looks bright and flat on an SDR display, as PQ does.

## Does the TV support HDR

`crates/tv-app/src/edid.rs` parses the CTA-861 HDR static metadata block from `/sys/class/drm/*HDMI*/edid`: EOTFs (SDR, HDR gamma, PQ, HLG), static metadata type 1, desired luminance, and YCbCr 4:2:2 and 4:2:0 support. The test uses the EDID of a real HDR10 monitor (800 nit, PQ, no HLG), `tests/data/edid_hdr_monitor.hex`, from the public linuxhw EDID collection. No EDID of the user's TV was available.

## The link

`tv_core::hdr::choose_hdr_link` works from the kernel mode clock and the HDMI 2.0 limit of 600 MHz TMDS character rate. 10 bit RGB needs pixel clock times 10/8: 4K60 (594 MHz) needs 742.5 MHz and does not fit, so it takes YCbCr 4:2:2 (594 MHz) and else 4:2:0. 4K30 and 1080p60 stay RGB. A link that cannot carry 10 bit gives SDR. `drm_hdr.rs` asks for `BT2020_YCC` on a subsampled link and `BT2020_RGB` on RGB.

## What the Pi 5 image ships

Read from the image build tree: Buildroot 2026.11, cage 0.3.1, wlroots 0.20.2, Mesa 26.2.8, kernel 6.12.61 (Raspberry Pi tree). cage 0.3.1 has no reference to colour management in its sources.

- wlroots 0.19.x never writes `HDR_OUTPUT_METADATA` or `Colorspace`. 0.20.0 and later do: `backend/drm/atomic.c` builds the blob from the output image description, `util.c` offers PQ only when the EDID has a type 1 PQ block, and `wlr_scene_set_color_manager_v1` plus the `wp_color_management_v1` protocol carry a client's image description to the output. 0.20.2 is new enough.
- The vc4 driver in 6.12 attaches the `Colorspace` property (`drm_mode_create_hdmi_colorspace_property`, `drm_connector_attach_colorspace_property`) and its EDID path handles `hdr_output_metadata` in `vc4_hdmi.c`.
- What is missing is on the cage side. Cage never creates a `wlr_color_manager_v1` and never calls `wlr_scene_set_color_manager_v1`, so no client can send an image description, and wlroots never sets the connector properties. The window also has to request `wp_color_management_v1` through the Wayland path of winit, which this tree does not do.

Two ways forward:

1. Patch cage to create the colour manager (about 20 lines in `cage.c`, a Buildroot patch in `buildroot/patches/cage`), and have the launcher create a surface image description with PQ and BT.2020 primaries and the content mastering metadata. Cost: one small cage patch and a Wayland protocol client in the launcher (the `wayland-protocols` 1.48 in the image has the protocol). The compositor then owns the connector, so recovery, CEC and the link reader keep working.
2. Replace cage with the launcher as DRM master and write the properties itself with an atomic commit. Cost: input, seat, VT and output handling move into the launcher, which is a larger change.

Route 1 is recommended. `drm_hdr.rs` (`DrmConnector` trait, `apply_decision`, the 32 byte `hdr_output_metadata` blob, tested against `FakeConnector`) is what route 2 would use directly and what a test of route 1 can compare against. Neither real device is written.

## wgpu surface colour space

wgpu 30 can request it. `SurfaceConfiguration::color_space` takes `SurfaceColorSpace::Bt2100Pq`, which the Vulkan backend maps to `VK_COLOR_SPACE_HDR10_ST2084_EXT`, and `SurfaceCapabilities::color_spaces(format)` reports whether the surface offers it. `window.rs` configures `Rgb10a2Unorm` with `Bt2100Pq` only when the capability is there, the setting is Auto, and `decide_hdr_output` says HDR. Whether the Mesa v3dv driver on the Pi exposes that colour space on a Wayland surface was not checked, because it needs the image and a TV. If it does not, the surface stays SDR and the box tone maps.

## Not verified on hardware: on box checks

1. `cat /run/tvbench/hdmi-state` while an HDR clip plays: expect 10 bpc, and at 4K60 YUV 4:2:2 or 4:2:0.
2. `modetest -M vc4 -c | grep -A3 -E 'Colorspace|HDR_OUTPUT_METADATA'`: the properties and their values.
3. `cat /sys/class/drm/card*-HDMI-A-*/edid | edid-decode | grep -A8 'HDR Static'`: what the TV claims.
4. Play `hdr10.mp4` and read the TV info screen. Today the TV shows SDR, which is expected until route 1 is built.
5. Report the result so it is recorded in `docs/status.md`.
