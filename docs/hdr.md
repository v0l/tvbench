# HDR

Status: HDR10 output from the desktop window is checked on a real HDR monitor on Linux (see below and [status.md](status.md)). HDR output to a real TV is not verified on hardware: the image path is checked in software only (lavapipe, fake DRM device, real HDR monitor EDIDs).

## Reading the stream colour

`tv_core::colour::ColourInfo` carries the range (SDR, HDR10, HDR10+, HLG, Dolby Vision variants), the mastering display and the content light level. Providers fill `Stream.colour`, `StreamInfo.colour` and `MediaItem.colour`. Jellyfin reads `VideoRangeType` per video stream, and a transcode does not claim the source range. When a provider gives nothing, `colour_probe` reads the first decoded frame through FFmpeg (transfer characteristic, mastering display and content light level side data). The Details meta line shows a badge only when the source is HDR, named by what it is.

## Two paths

`tv_core::hdr::decide_hdr_output` picks per frame. HDR output needs all of: the content is HDR10 or HLG, the display EDID reports PQ and static metadata type 1, and `choose_hdr_link` finds a link that carries 10 bit. There is no stored setting: `hdr_output` was retired and is deleted from `config.db` at start. For support `TVBENCH_HDR=off` forces SDR for one run, and the Output row of the playback info panel has a Show as SDR button that lasts until restart. In a window the surface must also offer the PQ colour space (`limit_to_surface`). Anything else tone maps to SDR. Dolby Vision is covered in [dolby-vision.md](dolby-vision.md): profile 5 and 8.2 are mapped with the RPU and then follow the same decision as HDR10.

### SDR path

`shaders/tonemap_sdr.wgsl` into the 8 bit scene target: YCbCr to BT.2020 non linear with bilinear chroma, PQ EOTF or the BT.2100 HLG inverse OETF with the OOTF (system gamma 1.2, 1000 nit nominal peak, 75 percent signal is 203 nits), the BT.2390 EETF on luminance (source peak from content light level, else mastering display, else 1000 nits, target white 203 nits per BT.2408), BT.2020 to BT.709, sRGB. For SDR content nothing changed: `tests/sdr_identity.rs` pins the showcase frame by hash.

### HDR path

The video pass writes linear BT.2020 into an `Rgba16Float` target (`tonemap_hdr.wgsl`, 1.0 is 203 nits, BT.2390 only when the display peak is below the source peak). The UI renders as before into the 8 bit target. `HdrComposer` then converts UI sRGB to linear BT.2020, composites it over the video in linear light, and encodes ST 2084 into an `Rgb10a2Unorm` target. Float is used for the video because linear light above 1.0 does not fit 10 bit unorm. The final target is 10 bit because that is what the link carries.

## Proof and tolerances

CPU references of the same formulas are in `glass/render/src/tonemap.rs`, generic over f32 and f64. The GPU result on lavapipe is compared with the f64 reference.

SDR path: tolerance is half an 8 bit step plus the largest f32 versus f64 difference measured on the same pixels (0.09 on ramps, 0.11 on the HDR10 clip, 0.005 on HLG). Worst GPU error: 0.55 on the HDR10 clip and 0.50 on the HLG clip. Three runs give the same numbers to every digit because lavapipe is deterministic. The margin on HLG is thin because the error there is the rounding itself: the mean is 0.25 codes, uniform rounding. No LUT or approximation is in the allowed value, the shader uses `pow` and `exp`.

HDR path (`tests/hdr_output.rs`), in 10 bit codes, tolerance = store bound + f32 vs f64 spread + f16 intermediate:

- Store bound 1.0 code. Measured in `tests/store_quantiser.rs`: lavapipe does not pick the nearest code when packing `Rgb10a2Unorm`, it lands within one code of the exact value (below it for fractions under half). The test fails if that bound is exceeded.
- f32 vs f64 spread: 0.006 to 0.009 codes, measured on the same inputs.
- f16 intermediate: the video target is half float, so the CPU reference rounds linear values to 11 significant bits and the difference is measured: 0.046 (HLG ramp), 0.048 (PQ ramp), 0.053 (HDR10 clip), 0.175 (HLG clip).
- Worst GPU error: 0.84 to 0.99 codes against tolerances of 1.05 to 1.18.

UI compositing over video is tested at a translucent pixel against the same chain, and a pixel outside the UI against the video only.

Test clips are 1 second, 320x180, generated with ffmpeg `smptehdbars` (no third party content): `crates/tv-app/tests/data/hdr10.mp4`, `hlg.mp4`, golden NV12 frames in `glass/render/tests/golden`.

Stills: ![SDR tone map before and after](media/hdr10-before-after.png) is the old BT.709 conversion (left) against the tone map (right). ![HDR output](media/hdr10-output-signal.png) is the SDR tone map (left) against the 10 bit PQ signal the TV would receive (right, top 8 bits per channel). The PQ signal looks bright and flat on an SDR display, as PQ does.

## Does the display support HDR

`crates/tv-app/src/edid.rs` parses the CTA-861 HDR static metadata block: EOTFs (SDR, HDR gamma, PQ, HLG), static metadata type 1, desired luminance, BT.2020 RGB colorimetry, and YCbCr 4:2:2 and 4:2:0 support. Tests use two real EDIDs: an 800 nit HDR10 monitor from the public linuxhw collection (`tests/data/edid_hdr_monitor.hex`) and a Samsung Odyssey G95SD (`tests/data/edid_odyssey_g95sd.hex`, serial string zeroed, 400 nits, PQ, no HLG). No EDID of the user's TV was available.

Where the EDID comes from:

- Direct display on the image: the connector the launcher drives.
- Windowed app on Linux: `read_window_display` reads `/sys/class/drm/*/edid` of connected connectors (HDMI and DisplayPort) and picks the one named like the window's monitor (`DP-1`). With no monitor name it takes the only connected display, and with several it reads nothing.
- macOS, Windows, Android, iOS and webOS windows: nothing is read yet, so the panel and Settings say the display was not read on this platform and HDR video is tone mapped to SDR. NSScreen EDR headroom and the DXGI output description are not wired in.

The decision tells four cases apart, and the info panel says which, naming the TV on the image and the display on a desktop: display not read (`DisplayNotRead`), read without HDR10 (`DisplayHasNoPq`), HDR10 display but the window surface offers no PQ colour space (`SurfaceHasNoPq`), and HDR output on. The panel also shows the stream's mastering display and content light level when the stream has them.

## The link

`tv_core::hdr::choose_hdr_link` works from the kernel mode clock and the HDMI 2.0 limit of 600 MHz TMDS character rate. 10 bit RGB needs pixel clock times 10/8: 4K60 (594 MHz) needs 742.5 MHz and does not fit, so it takes YCbCr 4:2:2 (594 MHz) and else 4:2:0. 4K30 and 1080p60 stay RGB. A link that cannot carry 10 bit gives SDR. `drm_hdr.rs` asks for `BT2020_YCC` on a subsampled link and `BT2020_RGB` on RGB.

## What the Pi 5 image ships

Read from the image build tree: Buildroot 2026.11, cage 0.3.1, wlroots 0.20.2, Mesa 26.2.8, kernel 6.12.61 (Raspberry Pi tree). cage 0.3.1 has no reference to colour management in its sources.

- wlroots 0.19.x never writes `HDR_OUTPUT_METADATA` or `Colorspace`. 0.20.0 and later do: `backend/drm/atomic.c` builds the blob from the output image description, `util.c` offers PQ only when the EDID has a type 1 PQ block, and `wlr_scene_set_color_manager_v1` plus the `wp_color_management_v1` protocol carry a client's image description to the output. 0.20.2 is new enough.
- The vc4 driver in 6.12 attaches the `Colorspace` property (`drm_mode_create_hdmi_colorspace_property`, `drm_connector_attach_colorspace_property`) and its EDID path handles `hdr_output_metadata` in `vc4_hdmi.c`.
- cage 0.3.1 never creates a `wlr_color_manager_v1`, so under cage no client can send an image description. A cage patch was built and run headless (the client saw the global and cage recorded a PQ BT.2020 description), then dropped, see the decision record below.

## Decision record: drive the display directly on the image

Decision: the Pi image drops cage and the launcher presents straight to the display. Linux desktop, Android and Windows keep the windowed backend and get HDR from the OS through the wgpu surface colour space.

What the sources say:

- Kernel 6.12 vc4 (`vc4_hdmi.c`, `drm_connector.c`): the HDMI connector has `Colorspace`, `max bpc` (up to 12 on the Pi 5 variants) and `HDR_OUTPUT_METADATA` (attached when max bpc is above 8). Atomic commits with a modeset write them, and the HDMI state helper builds the DRM infoframe from the blob.
- wgpu 30 with its `drm` feature offers `SurfaceTargetUnsafe::Drm { fd, plane, connector_id, width, height, refresh_rate }`. wgpu-hal's Vulkan backend acquires the display with `VK_EXT_acquire_drm_display` and makes a `VK_KHR_display` plane surface. It panics with `expect` if the acquire fails, so the seat must be checked first. The feature adds the MIT crates `drm`, `drm-ffi`, `drm-sys` and `linux-raw-sys`.
- Mesa 26.2.8 v3dv lists `KHR_display`, `EXT_direct_mode_display`, `EXT_acquire_drm_display` and `EXT_hdr_metadata`. Its display WSI offers `A2B10G10R10` and `A2R10G10B10` with `VK_COLOR_SPACE_HDR10_ST2084_EXT`, and on the first flip after a colour space change it writes `HDR_OUTPUT_METADATA` and `Colorspace` itself with a modeset. So the Vulkan route writes the connector without our code.
- Limit of that route: wgpu has no call for `vkSetHdrMetadataEXT`, so Mesa sends the display's own EDID values as mastering data, not the content's. Content metadata needs our `DrmConnector` writer (`drm_hdr.rs`) or an upstream wgpu change.
- EGL on GBM is the alternative if Vulkan display fails on the Pi. Our writer then does all the connector work, and the swapchain is a GBM surface. It is more code and not needed unless the Vulkan route fails.
- Master and input: libseat with seatd (already in the image) hands over the DRM fd and revokes it on VT switch. Input stays our evdev reader. Hotplug comes from udev.
- What a compositor free launcher loses: winit, multi window, and window management for web apps. The player renders through our own wgpu texture, so video is unaffected. The browser for web apps needs its own plan.

Built here and tested with fakes (`tests/direct_display.rs`): the `DisplayBackend` seam (`display_backend.rs`), `DirectDisplay` over `Seat`, `Hotplug` and `DrmDevice` traits (`direct_display.rs`), the `direct-drm` cargo feature, and the present path: `max bpc`, metadata blob and `Colorspace` written once per change, 10 bit frame for HDR, SDR clear on content change, pause on seat loss, rewrite on seat return or hotplug, SDR fallback with the reason when the connector refuses.

Not verified on hardware: that v3dv acquires the vc4 display through `VK_EXT_acquire_drm_display`, that wgpu presents there, that the TV receives the infoframe, and the real libseat and udev implementations. Built and tested against fakes only: `LibseatSeat` (fake function table), `UdevHotplug` (recorded uevent bytes), `KmsDevice` (fake `KmsIo`, one atomic commit with `max bpc`, the metadata blob and `Colorspace`), and `present.rs` (format and colour space plan, acquire check, offscreen lavapipe render), and `direct_run.rs` (the present loop and first frame file against an offscreen target). `main.rs` takes that path only when `TVBENCH_DISPLAY=direct`; the image default stays cage, and `tvbench-start` falls back to cage after 2 starts without a first frame. The real `DrmKms` over the drm crate and the netlink socket have never touched a card.

Plan if Vulkan display fails on v3dv (EGL on GBM): add the `gbm` and `khronos-egl` crates (both MIT), open a `gbm_device` on the seat fd, create an EGL surface on a GBM surface with an `A2B10G10R10` format, render through the same glass renderer into a GL texture path, lock the front buffer after each swap, add it as a framebuffer with `drm_mode_addfb2` and flip it in the same atomic commit that `KmsDevice` already builds. `max bpc`, the blob and `Colorspace` stay ours as written. Nothing from the sources shows the Vulkan route cannot work on v3dv, so this is not started.

The cage patch, for the record: about 100 lines in `cage.c` and `output.c` creating the colour manager, setting it on the scene, and copying a PQ BT.2020 surface description to the output state. It worked headless on pixman. wlroots refused it on the headless output because the output lacks PQ support, which is correct.

## wgpu surface colour space

The software decode path keeps 10 bit video as P010 frames and reads the stream colour (transfer, mastering display, content light) from the container, so a 10 bit HDR10 file on the software path still turns HDR output on. The device is opened by `gpu_device::open`, which asks for `TEXTURE_FORMAT_16BIT_NORM` when the adapter has it, needed for 10 bit planes. When a file is HDR but the decode path returns no colour, the info panel says `decoder path drops HDR metadata` under Why SDR.

wgpu 30 can request it. `SurfaceConfiguration::color_space` takes `SurfaceColorSpace::Bt2100Pq`, which the Vulkan backend maps to `VK_COLOR_SPACE_HDR10_ST2084_EXT`, and `SurfaceCapabilities::color_spaces(format)` reports whether the surface offers it. `window.rs` owns its swapchain and reconfigures it to `Rgb10a2Unorm` with `Bt2100Pq` while `decide_hdr_output` says HDR and the surface offers the colour space, and back to the SDR format when it does not. The tone map targets the display's EDID peak.

On Linux with Hyprland and NVIDIA this is the whole request: the Vulkan driver sends the compositor a BT.2020 PQ image description, and with `cm_auto_hdr` Hyprland switches the connector to `BT2020_RGB` with a PQ metadata blob built from the panel's EDID while the window is fullscreen. A tiled window stays SDR on the link and the compositor converts. Run on a real display, see [status.md](status.md):

```
TVBENCH_SKIP_SETUP=1 TVBENCH_KIOSK=1 TVBENCH_DECODE=software \
  tvbench --bench --bench-scenarios DIR --bench-scenario NAME --bench-item /path/clip/hdr10.mp4
```

with a scenario of a `play` step and an `info` step, and the connector read before, during and after with lumina's `scripts/drm_hdr_state.py /dev/dri/card0 DP-1`. Put the clip in a folder of its own: the benchmark source scans the clip's folder. The surface colour space on the Pi's Mesa v3dv under Wayland was not checked. If it is missing, the panel says the window cannot ask for HDR and the box tone maps.

## Not verified on hardware: on box checks

1. `cat /run/tvbench/hdmi-state` while an HDR clip plays: expect 10 bpc, and at 4K60 YUV 4:2:2 or 4:2:0.
2. `modetest -M vc4 -c | grep -A3 -E 'Colorspace|HDR_OUTPUT_METADATA'`: the properties and their values.
3. `cat /sys/class/drm/card*-HDMI-A-*/edid | edid-decode | grep -A8 'HDR Static'`: what the TV claims.
4. Play `hdr10.mp4` and read the TV info screen. Today the TV shows SDR, which is expected until the direct backend runs on the image.
5. Report the result so it is recorded in `docs/status.md`.
