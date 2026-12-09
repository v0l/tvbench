# Pi 5 frame times per quality level

Measured on the real Pi 5 (V3D 7.1.7.0 Vulkan, Debian image, 4 cores) with the `menus` scenario, which scrolls Home, opens details, settings and search. Frame times are the total per frame over the whole scenario. Budget is 16.67 ms (60 Hz). "Within budget" is the share of frames at or under 16.67 ms. Nothing throttled in any run.

## Headless, V3D, per quality level

`--bench-headless --bench-size WxH --bench-hz 60` on the box: the real renderer and the real GPU, no window and no HDMI scanout. The frame time is build plus encode plus the wait for the GPU queue to drain, so it is the GPU cost of the scene.

| Size | Quality | fps | Lowest ms | p50 ms | p95 ms | p99 ms | Home scroll down p50 ms | Within budget | Peak temp C | Holds 60 fps |
|---|---|---|---|---|---|---|---|---|---|---|
| 1920x1080 | low | 33.3 | 13.9 | 27.4 | 40.7 | 54.2 | 31.5 | 0.5% | 68.8 | no, 1.6x over at p50 |
| 1920x1080 | medium | 27.5 | 14.3 | 34.8 | 52.8 | 70.0 | 45.1 | 0.4% | 71.1 | no, 2.1x over |
| 1920x1080 | high | 23.3 | 23.5 | 40.1 | 61.6 | 87.6 | 44.5 | 0.0% | 79.8 | no, 2.4x over |
| 3840x2160 | low | 8.9 | 54.8 | 114.5 | 151.6 | 174.3 | 126.4 | 0.0% | 77.1 | no, 6.9x over |
| 3840x2160 | medium | 7.9 | 69.6 | 124.8 | 175.2 | 214.8 | 158.4 | 0.0% | 77.7 | no, 7.5x over |
| 3840x2160 | high | 9.9 | 52.5 | 105.1 | 139.5 | 151.0 | 110.5 | 0.0% | 73.2 | no, 6.3x over |

The 4K high run came out faster than low and medium. The 4K runs are 4 to 6 times the 1080p frame time and the order between levels is inside the run to run spread there, so read 4K as one band of 100 to 125 ms at p50 and not as a ranking of levels.

Every run was classed present bound: CPU work (scene build plus encode) was 2 to 5 ms per frame and the rest was waiting for the GPU. The renderer is GPU bound at every level and size.

## Window under cage at 2560x1440

`tvbench --bench` in a window under cage on the real HDMI display, the mode the display picks and the mode users get today. The frame time is the gap between presented frames.

| Quality | fps | Lowest ms | p50 ms | p95 ms | p99 ms | Home scroll down p50 ms | Within budget | Peak temp C | Holds 60 fps |
|---|---|---|---|---|---|---|---|---|---|
| low | 18.4 | 4.2 | 50.1 | 66.8 | 83.4 | 66.7 | 0.8% | 73.2 | no, 3.0x over |
| medium | 18.2 | 4.2 | 50.1 | 66.8 | 83.4 | 66.7 | 0.8% | 73.8 | no, 3.0x over |
| high | 17.5 | 4.5 | 50.2 | 83.4 | 83.5 | 66.7 | 0.9% | 74.3 | no, 3.0x over |

Frame times land on multiples of 16.7 ms: the window path is paced by vsync on top of a GPU that cannot finish a frame in one interval. The levels do not differ here, so at 1440p under cage the blur settings are not what limits the frame.

## Direct display at 2560x1440

`TVBENCH_DISPLAY=direct`, `medium`, no compositor: 17.5 fps, lowest 11.0 ms, p50 66.2 ms, p95 84.4 ms, p99 97.1 ms, within budget 2.6%, 73.2 C. This is not better than cage on the menus scenario.

## Where the GPU time goes

`--bench-passes` turns on wgpu timestamp queries and adds a per pass table to the report and the html page (mean ms per frame over the run). Headless V3D, menus scenario, quality low.

| Pass | 1080p before ms | 1080p after ms | 1440p after ms |
|---|---|---|---|
| scene (all quads and text) | 21.7 | 15.1 | 26.6 |
| blur down to half | 1.57 | 1.57 | 3.00 |
| blur down to quarter and eighth, blur h and v, final | 0.6 | 0.6 | 1.0 |

Blur is under 10 percent at every size, so blur size, blur passes and the target format are not the lever. The scene pass is 87 to 91 percent. Dropping draw kinds in the scene (1080p low, p50 of the whole frame): without images 17.9 ms against 27.3, without shadows 25.9, without rings 26.6, without text 26.2. A fragment shader that returns one flat colour leaves the scene at 5.2 ms, so about 15 ms was the cost of the single shader that handled every draw kind. The V3D ran at its configured 960 MHz during the runs.

The fix is one fragment entry point per draw kind (`fs_fill`, `fs_shadow`, `fs_ring`, `fs_image`, `fs_shine`, `fs_radial`), with batches split by kind so the pipeline changes between kinds only. Stills are byte identical (the pinned sdr hash test passes).

Tried and dropped (each measured A/B on the Pi): anisotropy clamp 1 (no change), blend off (no change), skipping the clip maths for unclipped quads (0.2 ms, inside the noise), a cheaper dither hash (0.6 ms, changes the pixels and the pinned hash), removing the dither (1.7 ms, changes the pixels).

## After the shader split

A/B on the Pi, alternating runs of two binaries, 1080p low menus: p50 27.2 ms before, 19.5 ms after, p95 39.0 to 28.0. Two A/A runs of the same binary differ by 0.1 ms on p50.

| Size | Quality | Before p50 ms | After p50 ms | After fps | After p95 ms |
|---|---|---|---|---|---|
| 1920x1080 | low | 27.4 | 20.2 | 49 | 29.0 |
| 1920x1080 | medium | 34.8 | 20.3 | 49 | 29.3 |
| 1920x1080 | high | 40.1 | 21.5 | 46 | 30.6 |
| 2560x1440 | low | n/a | 34.5 | 29 | 49.0 |
| 2560x1440 | medium | n/a | 34.7 | 29 | 48.6 |
| 2560x1440 | high | n/a | 36.7 | 27 | 51.8 |
| 3840x2160 | low | 114.5 | 73.9 | 13.5 | 97.9 |
| 3840x2160 | medium | 124.8 | 74.5 | 13.4 | 100.4 |
| 3840x2160 | high | 105.1 | 78.7 | 12.7 | 103.9 |

No level holds 60 fps at any size yet. The best is 1080p low at 49 fps. The remaining cost is the scene pass at about 15 ms per 2 Mpx frame (7 ns per pixel): the fragment work per pixel of the remaining shader (rounded rect distance, per kind maths, clip, dither) and the overdraw, about 6 Mpx of filled rects, 4 Mpx of images and shadows per 1080p frame. The next steps are a cheaper rounded rect path for quads with no corner radius, a separate opaque path for the full screen background, and a render scale below native for 4K.

## Coverage per draw kind

`--bench-passes` also prints the pixels each draw kind covers per frame, counted from the painter output. Home at 1080p: fill 6.5 Mpx in 57 quads, image 3.8 Mpx in 39, shadow 0.9 Mpx, ring 0.6 Mpx, radial 0.5 Mpx, about 12 Mpx for a 2.1 Mpx frame, so every pixel is shaded about six times. On the Pi, dropping a kind after the split (1080p low p50): no images 15.0 ms against 20.6, no fills 11.8 ms, no shadows and rings 19.4 ms. Fills and images are the cost.

Measured and not kept on the Pi: a cheaper path for radius 0 quads in the rounded rect distance (scene 15.4 ms against 15.1, slower). An opaque pass for the background was not built: blending off changed nothing (A/B, 0.1 ms), and the background is 2 Mpx of the 12, so skipping its blend cannot reach the cost; real overdraw removal needs front to back depth, which is a larger change.

## Render scale

The renderer draws the scene into a target of `render_scale` times the output size (`Renderer::render_scale`, 0.25 to 1, never while a video layer is up) and the final blit upsamples bilinearly. Text and coverage follow the scale. The auto governor takes the scale down only after every quality level is spent: after 20 late frames the scale becomes the current scale times the square root of the budget over the mean late frame time, never below 0.5, and returns to 1 after a minute of frames that are not late. `--bench-scale S` pins it for a run. Stills: at 0.5 the showcase differs from a 2x2 box shrink of the full render by 0.96 levels mean absolute error (test `half_scale_renders_a_half_size_target_that_matches_the_full_render_when_shrunk`).

Scene pass at 4K, same menus scenario:

| GPU | scale 1.0 scene ms | scale 0.5 scene ms | frame p50 1.0 | frame p50 0.5 |
|---|---|---|---|---|
| Pi 5 V3D, low | 59.4 | 15.1 | 74.1 | 20.1 |
| NVIDIA RTX PRO 6000 (GPU1), high | 0.149 | 0.045 | 0.49 | 0.37 |
| NVIDIA RTX 2060 (Windows, Vulkan), showcase | 0.803 | 0.155 | 1.74 | 0.82 |
| Apple M1 Pro (Metal), showcase | 3.86 | 0.86 | 3.39 | 1.36 |

It helps every GPU in proportion to the fill cost; it matters on the Pi, where 4K at 0.5 is 20 ms (50 fps) against 74 ms.

## Other GPUs

The same per pass table on other adapters, same renderer, before the split (the revert of the split with the timers kept) against after, three alternating runs each. Differences are inside the run to run spread on all of them, so the split costs nothing where the fill is cheap:

| GPU | Size | Before scene ms | After scene ms | Spread of the same binary |
|---|---|---|---|---|
| NVIDIA RTX PRO 6000 (GPU1, Vulkan), menus 4K high | 3840x2160 | 0.176, 0.178, 0.176 | 0.155, 0.154, 0.154 | 0.002 |
| NVIDIA RTX 2060 (Windows, Vulkan), showcase | 1920x1080 | 0.217, 0.219, 0.217 | 0.216, 0.218, 0.218 | 0.002 |
| Apple M1 Pro (Metal), showcase | 1920x1080 | 0.835 to 0.852 | 0.844 to 0.848 | 0.02 |
| lavapipe (CPU, relative only, not a GPU number), menus 1080p low | 1920x1080 | 5.49, 5.79, 5.15 | 5.33, 5.33, 5.15 | 0.3 |

On the RTX PRO 6000 the whole menus frame is 0.06 ms of GPU time at 1080p and 0.19 ms at 4K, so the V3D cost is a fill and tile memory cost that a desktop GPU does not show. The split helped the Pi by 6 ms and the RTX PRO 6000 by 0.02 ms and regressed none.

To measure any adapter without the app: `cargo run --release -p glass_bench_render --features kit,bundled-fonts --example passcost -- --width 3840 --height 2160 --scale 0.5`.

## Quality ladder

No level holds 60 fps at 1080p, 1440p or 4K, so no ladder is set from a "holds 60 fps" rule. The default stays `auto` and starts at High. After the shader split the three levels are within 1.3 ms of each other at 1080p (20.2, 20.3, 21.5 ms), so Auto stays on High at 1080p: its 21.5 ms is under the 23.3 ms late threshold (1.4 intervals), so no frame counts as late. At 1440p and 4K nearly every frame is late and Auto steps to Low. The governor test `pi_5_frame_times_keep_1080p_on_high_and_step_1440p_and_4k_down` records the measured frame times. On the desktop GPUs every size is far under the budget, so Auto stays at High and full scale there.

## Measure again

```
scripts/pi-quality-matrix.sh <pi> 1080p
scripts/pi-quality-matrix.sh <pi> 2160p
```

Each run does the `menus` scenario at `low`, `medium` and `high`, pulls the csv and json, and prints `tvbench-bench report` for each. Stop `tvbench.service` first and check that no `cage` or `tvbench` process is running. For the player at each level, change the scenario in the script to `both` and add `--bench-item <provider:id>`. See [benchmark.md](benchmark.md).
