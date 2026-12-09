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

## Quality ladder

No level holds 60 fps at 1080p, 1440p or 4K, so no ladder is set from a "holds 60 fps" rule. The default stays `auto`. Auto starts at High (`TVBENCH_QUALITY` unset) and only steps down on this box: with 99 percent of frames late it reaches Low within seconds of the first 120 intervals, and it can only climb back after 3600 intervals without a late frame, which never happens at these frame times. So the user sees Low on the Pi, and Low is still 1.6 times over budget at 1080p. The cost has to come down first: at 1080p even `low` takes 27 ms for an idle Home, so the blur passes and the wide target are the first thing to cut, then the 4K path needs a render scale below native.

## Measure again

```
scripts/pi-quality-matrix.sh <pi> 1080p
scripts/pi-quality-matrix.sh <pi> 2160p
```

Each run does the `menus` scenario at `low`, `medium` and `high`, pulls the csv and json, and prints `tvbench-bench report` for each. Stop `tvbench.service` first and check that no `cage` or `tvbench` process is running. For the player at each level, change the scenario in the script to `both` and add `--bench-item <provider:id>`. See [benchmark.md](benchmark.md).
