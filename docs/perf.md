# Pi 5 frame times per quality level

No Pi 5 numbers are recorded yet. This page is filled in from a run on the box, never from a desktop run.

## Measure

Set the display to 1920x1080, then to 3840x2160, and run the matrix once per mode. The window run uses the real display mode, so the label names the mode:

```
scripts/pi-quality-matrix.sh <pi> 1080p
scripts/pi-quality-matrix.sh <pi> 2160p
```

Each run does the `menus` scenario at `low`, `medium` and `high`, pulls the csv and json, and prints `tvbench-bench report` for each. For the player at each level, change the scenario in the script to `both` and add `--bench-item <provider:id>`. See [benchmark.md](benchmark.md).

## Table to fill

| Mode | Quality | p50 ms | p95 ms | p99 ms | Holds 60 fps |
|---|---|---|---|---|---|
| 1080p | low | | | | |
| 1080p | medium | | | | |
| 1080p | high | | | | |
| 2160p | low | | | | |
| 2160p | medium | | | | |
| 2160p | high | | | | |

The default quality ladder is set from the highest level per mode that holds 60 fps.
