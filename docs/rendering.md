# Rendering and anti-aliasing

Measured on this desktop with lavapipe (`cargo run --release -p tv-render --example aameasure -- 1920 out/aa`). Each class is rendered at the output size and compared with the same frame rendered at 4x size and box filtered down. The number is the mean absolute error per channel (0 to 255) over edge pixels of the reference, then over the whole region.

## Results at 1920x1080

| class | before (edge / region) | mips (edge / region) | mips and MSAA 4x (edge / region) |
|---|---|---|---|
| card edges | 0.43 / 0.02 | 0.43 / 0.02 | 0.43 / 0.02 |
| hero gradient | 0.35 / 0.36 | 0.35 / 0.36 | 0.35 / 0.36 |
| focus ring | 0.26 / 0.04 | 0.26 / 0.04 | 0.26 / 0.04 |
| focus glow | 0.41 / 0.17 | 0.41 / 0.17 | 0.41 / 0.17 |
| poster 2x minified | 8.94 / 4.35 | 2.71 / 1.32 | 2.71 / 1.32 |
| poster 4x minified | 16.02 / 4.64 | 2.03 / 0.58 | 2.03 / 0.58 |
| icons | 0.87 / 0.07 | 0.87 / 0.07 | 0.87 / 0.07 |
| text | 23.67 / 2.48 | 23.67 / 2.48 | 23.67 / 2.48 |
| blur panel | 0.72 / 0.35 | 0.72 / 0.35 | 0.72 / 0.35 |

The same run at 960x540 gives poster 2x 8.62 to 2.26 and poster 4x 2.62 to 0.77.

What this says:

- Shapes drawn with analytic coverage (cards, rings, glow, icons, gradients, panels) are already within 0.5 of the reference on edges. MSAA does not improve them, because the shader already computes coverage. It changes nothing measurable here.
- Posters minified by 2x and 4x were the worst class after text. Mip chains with trilinear and 4x anisotropic filtering cut the edge error by 3x and 8x.
- Text scores high only because the text is compared at 1x with a reference whose glyph hinting and subpixel bins differ at 4x. The 1x crop (below) is greyscale anti-aliased and visually matches the reference. Test `white_text_has_grey_edges_with_no_colour_fringe` asserts that edge pixels of white text on black have no channel spread above 2, with MSAA off and on.

## The photo from the Pi 5

The user's macro photo shows green on one side and magenta on the other of white glyph edges. The renderer cannot produce that: it writes greyscale coverage (test above) and the surface is plain RGB. Colour fringes on white text are what chroma subsampling looks like.

How the kernel picks the format (raspberrypi/linux rpi-6.12.y, read, not run on the Pi):

- `drm_hdmi_state_helper.c` `hdmi_compute_config` starts at the connector's `max bpc` and tries RGB first, then YUV 4:2:2, per bpc, dropping bpc by 2 down to 8. The first combination whose TMDS character rate the driver accepts wins. YUV 4:2:0 is not implemented ("TODO: YUV420 is unsupported"), and vc4 registers only RGB, YUV 4:2:2 and YUV 4:4:4.
- A 4K60 mode needs a 594 MHz character rate for 8 bpc RGB. When `hdmi_enable_4kp60=1` is set the driver accepts it, so a sink that accepts 8 bpc RGB at 594 MHz is driven as RGB. If the rate for RGB at a given bpc is refused, the helper falls to YUV 4:2:2, which is exactly the fringe in the photo.
- The result is visible in the atomic state dump: `output_bpc`, `output_format` (`RGB`, `YUV 4:2:2`, `YUV 4:4:4`) and `tmds_char_rate` per connector, in `/sys/kernel/debug/dri/*/state` on the Pi. `modetest -c` lists the modes the sink offers.

So the cause for the photo is most probably the link format (4:2:2 at 4K60), not scaling and not rasterisation. This is unverified until someone reads the state file on the real box:

```sh
cat /sys/kernel/debug/dri/*/state | grep -E "mode:|output_bpc|output_format|tmds_char_rate"
```

If it says `YUV 4:2:2`, switch the TV to a mode that stays RGB (1080p60 or 3840x2160 at 30 Hz) and look at the same text again. `crates/tv-app/src/hdmi_link.rs` parses that dump into mode, bpc and format (`HdmiLink::summary`, `subsampled`), tested on a sample dump. It is not yet shown on a Settings row or picked automatically: that needs the state file read on the box and a `TVBENCH_MODE` choice made from the mode list the kernel reports.

Scaling by cage is ruled out by the app side only as far as the surface size goes: `crates/tv-app/src/surface_size.rs` creates the surface at the output mode size in kiosk mode when the window is smaller, and logs a line with the window, mode and scale factor (a warning when the window is smaller than the mode).

Text positioning: glyphon snaps glyphs to physical pixels only when `snap_to_physical_pixel` is set on a glyph, and it uses subpixel bins otherwise. tvbench does not set it, and cosmic-text hinting is `Disabled` by default, so glyphs have subpixel positions.

## Text, measured at the real size

The first table compared 1x text with a 4x render and the number was large, which I wrongly put down to the comparison. The aligned test (`cargo run --release -p tv-render --example textmeasure`) renders the same string at scale 1, 1.5 and 2 (the factors for 1080p and 4K outputs), sizes 20, 28 and 40, at whole and fractional origins, against the same string rendered at 4x scale and box filtered, with a search over small shifts to line up the baselines. Edge MAE over edge pixels, aligned:

| scale | before (hinted stems) | after (no hinting) |
|---|---|---|
| 1 | 8.65 to 10.33 | 3.34 to 5.56 |
| 1.5 | 7.97 to 10.03 | 3.40 to 4.48 |
| 2 | 8.14 to 12.44 | 2.61 to 4.31 |

Region MAE fell from 0.2 to 1.6 down to 0.09 to 0.32. So the text really did alias: swash hints every glyph unless `DISABLE_HINTING` is set, which snaps stems and baselines to whole pixels. That gives the stair steps and alternating stem weights. Glyph positions were already subpixel (4 horizontal bins) and the origin is not rounded in `scene.rs`. The atlas is sampled with nearest at integer positions, which is correct for glyph quads. Glyphs are now cached unhinted (`CacheKeyFlags::DISABLE_HINTING` on the text attributes in `crates/tv-render/src/text.rs`). The golden image was re-blessed for that reason. Test `text_stems_are_not_hinted_to_whole_pixels` fails on the hinted renderer (aligned edge 9.60 at scale 1, size 28, limit 6.5) and passes now. It stays above the shapes (under 1) because glyph outlines are thin and the 4x reference is itself rasterised.

The words from the photo, "twork to", at 28 px (real size, then 4x zoom). Before: ![](rendering/twork_before_1x_real.png) ![](rendering/twork_before_1x_zoom.png) After: ![](rendering/twork_after_1x_real.png) ![](rendering/twork_after_1x_zoom.png) Reference: ![](rendering/twork_reference_1x_zoom.png). The 2x versions are `twork_before_2x_*` and `twork_after_2x_*`. This is a software render; the photo's green and magenta fringes are not in either, which is why the link format is still the suspect for the colour.

## Reading the link format on the box

The image has no shell and debugfs is root only, so the launcher cannot read the state itself. `tvbench-hdmi-link.service` (root oneshot, script `usr/libexec/tvbench-hdmi-link`) mounts debugfs if needed, waits for the launcher's first frame file, reads `/sys/kernel/debug/dri/*/state` and again 30 s later, and writes the HDMI connector lines (mode, `max_requested_bpc`, `output_bpc`, `output_format`, `tmds_char_rate`) to `/data/tvbench/diag/hdmi.txt`, to `/boot/tvbench-diag/hdmi.txt` on the card (same directory and remount method as the boot record unit) and to `/run/tvbench/hdmi-state`, world readable, which the launcher reads. Settings shows a Display link row with the mode, bit depth and format, and a hint when the colour is subsampled. The row appears only when that file exists. It is separate from the System row of the boot record work. Tested on this desktop with a fake debugfs directory and a sample dump (`crates/tv-app/tests/hdmi_unit.rs`); not run on the Pi.

## What changed

- Textures get a full mip chain at upload, built on the CPU (`crates/tv-render/src/mips.rs`, alpha weighted so transparent texels do not bleed colour) and sampled with a trilinear, 4x anisotropic sampler. Cost per poster: a full chain is 4/3 of the base. A 240x360 poster is 337 KB base and 449 KB with mips (112 KB extra); the 480x720 poster used in the measurements is 1.35 MB and 1.8 MB. `Renderer::texture_bytes` counts the chain. CPU time for the chain on this machine is small, but it is unmeasured on the Pi.
- MSAA 4x on the main scene target, behind the quality ladder: High 4, Medium 1, Low 1. `Renderer::msaa_override` forces a count for tests. It falls back to 1 when the adapter cannot do the sample count or while a video layer is attached. `auto` keeps choosing from the measured frame time, as before. The Pi 5 cost is unmeasured: lavapipe is software. To check on the box: `TVBENCH_QUALITY=high` and read the frame stats overlay against `TVBENCH_QUALITY=medium`.
- Surface size follows the output mode in kiosk mode (`plan_surface`, tested with fake sizes for 1080p, 4K, desktop windows and zero sizes).

## Crops at 4x zoom (960x540 frame)

Before (no mips, no MSAA), then mips and MSAA:

| crop | before | after |
|---|---|---|
| poster edge | ![](rendering/poster_before.png) | ![](rendering/poster_msaa.png) |
| focus ring | ![](rendering/ring_before.png) | ![](rendering/ring_msaa.png) |
| rounded card corner | ![](rendering/card_before.png) | ![](rendering/card_msaa.png) |
| text | ![](rendering/text_before.png) | ![](rendering/text_msaa.png) |

Reference for the text crop: ![](rendering/text_reference.png)

Card, ring and text crops are identical before and after, as the table says.
