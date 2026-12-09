# Pi 5 frame times per quality level

Measured on the real Pi 5 (V3D 7.1.7.0 Vulkan, Debian image, 4 cores) with the `menus` scenario, which scrolls Home, opens details, settings and search. Frame times are the total per frame over the whole scenario. Budget is 16.67 ms (60 Hz).

## Headless, V3D, per quality level

`--bench-headless --bench-size WxH --bench-hz 60` on the box: the real renderer and the real GPU, no window and no HDMI scanout. The frame time is build plus encode plus the wait for the GPU queue to drain, so it is the GPU cost of the scene.

| Size | Quality | fps | p50 ms | p95 ms | p99 ms | Home scroll down p50 ms | Peak temp C | Holds 60 fps |
|---|---|---|---|---|---|---|---|---|
| 1920x1080 | low | 33.3 | 27.4 | 40.7 | 54.2 | 31.5 | 68.8 | no |
| 1920x1080 | medium | 27.5 | 34.8 | 52.8 | 70.0 | 45.1 | 71.1 | no |
| 1920x1080 | high | 23.3 | 40.1 | 61.6 | 87.6 | 44.5 | 79.8 | no |
| 3840x2160 | low | 8.9 | 114.5 | 151.6 | 174.3 | 126.4 | 77.1 | no |
| 3840x2160 | medium | 7.9 | 124.8 | 175.2 | 214.8 | 158.4 | 77.7 | no |
| 3840x2160 | high | not measured | | | | | | no |

Every run was classed present bound: CPU work (scene build plus encode) was 2 to 5 ms per frame, the rest was waiting for the GPU. The renderer is GPU bound at every level and size, and 4K costs about 4 times the 1080p frame time, which is the pixel ratio. Throttling was not seen in any run, and the highest temperature was 79.8 C.

## In a window under cage

One run, `medium`, in a window under cage at 2560x1440 (the mode the display picked): p50 50.1 ms, p95 66.8 ms, p99 83.4 ms, 18.4 fps, 66.1 C, no throttling. The frame times land on multiples of 16.7 ms, so the window path is paced by vsync on top of a GPU that cannot finish a frame in one interval.

## What this says for the quality ladder

No level holds 60 fps at 1080p or 4K, so the ladder cannot be set from a "holds 60 fps" rule yet. The default stays `auto`. The cost has to come down first: at 1080p even `low` takes 27 ms for an idle Home, so the blur passes and the wide target are the first thing to cut, then the 4K path needs a render scale below native.

## Measure again

```
scripts/pi-quality-matrix.sh <pi> 1080p
scripts/pi-quality-matrix.sh <pi> 2160p
```

Each run does the `menus` scenario at `low`, `medium` and `high`, pulls the csv and json, and prints `tvbench-bench report` for each. Stop `tvbench.service` first and check that no `cage` or `tvbench` process is running. For the player at each level, change the scenario in the script to `both` and add `--bench-item <provider:id>`. See [benchmark.md](benchmark.md).
