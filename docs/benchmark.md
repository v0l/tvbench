# Benchmark

`tvbench --bench` runs a scripted scenario through the real renderer and input path, records one row per frame and one row of system counters per second, and writes a summary. `tvbench-bench` reads the files. The run ends on its own and exits 0, so an ssh call returns.

## Run it on the box

```bash
ssh root@<pi> 'tvbench --bench --bench-scenario menus'
ssh root@<pi> 'tvbench --bench --bench-scenario player --bench-item <provider:id>'
ssh root@<pi> 'tvbench --bench --bench-scenario player --bench-item /data/clip.mkv --bench-secs 30'
ssh root@<pi> 'tvbench --bench --bench-scenario both --bench-item <provider:id>'
```

The service sets `TVBENCH_BENCH=1` (with `TVBENCH_BENCH_SCENARIO`, `TVBENCH_BENCH_ITEM`) for the same effect. Stop `tvbench.service` first when the launcher is running on the display, or the benchmark window and the launcher compete for the screen. Without `--bench` or `TVBENCH_BENCH` nothing is recorded and no file is written.

With a fresh config dir the app boots into first run setup and the play step waits there until the stall timer ends the run. Set `TVBENCH_SKIP_SETUP=1` for a run with an empty config. A file item is played through a local folder source over the file's own folder, so put the clip in a folder of its own.

| Option | Meaning |
|---|---|
| `--bench-scenario NAME` | `menus` (default), `player`, `both`, or a TOML file name in the scenario dir |
| `--bench-item ID` | a `provider:id` item, or an absolute file path played through a local folder source |
| `--bench-secs N` | play time of the player scenario, default 20 |
| `--bench-out DIR` | output dir, default `/data/tvbench/bench`, else `<config dir>/bench` on a desktop |
| `--bench-scenarios DIR` | extra scenario TOML files, a file there overrides a built in one |
| `--bench-quality low\|medium\|high` | pin the quality level, otherwise the normal setting applies |
| `--bench-headless` | no window, a headless GPU device, for desktop and software Vulkan runs |
| `--bench-size WxH`, `--bench-hz N` | headless only: the frame size and the refresh interval to judge against |

The scenario files are in `dist/bench/`, compiled into the binary and also installed to `/usr/share/tvbench/bench` as examples to copy (pass a changed copy with `--bench-scenarios DIR`). A step is one of `idle` (wait secs), `keys` (a list of up, down, left, right, select, back, with `repeat`), `tab` (open a tab), `play` (start the item), `info` (open the info panel), `seek` (jump secs) or `include` (another scenario).

## Audio output and the stall watchdog

The window run (the one on the box) attaches the real player and uses the audio settings from the config dir (the `audio` setting, the same output, volume and delay as normal playback), so the user hears the benchmark. If the saved output is missing the normal fallback to the default output applies. The headless run (`--bench-headless`) uses a fakesink and never plays sound. Both paths attach the player through the same function, `attach_player_for_scenario`, and a source test fails if the window path stops calling it.

A play step that ends with no decoded frame stops the run with `player_stalled` in the json meta (step, seconds waited, decoder, frames decoded, decode queue depth), writes the files and exits non zero. A second timer thread covers a run that never reaches a frame boundary: when the scenario length plus 30 s has passed it writes the same marker and exits with code 2. An ssh call therefore always returns.

When the player reports a failure (a pipeline error, a failed start) during a play step, the run stops at once with `player_error` in the json meta holding the player's own text, and exits non zero. The player's log lines go to stderr and the log file, see [logging.md](logging.md); `RUST_LOG=tv_app=debug` shows more.

The `conformance` scenario plays one item for `--bench-secs` and nothing else. `tvbench-bench conformance DIR...` judges the runs and prints one row per cut, see [playback-fixtures.md](playback-fixtures.md).

## Pull and read the results

```bash
scp -r root@<pi>:/data/tvbench/bench/ .
tvbench-bench report bench/bench-1700000000.json
tvbench-bench report before.json after.json
tvbench-bench html bench/bench-1700000000.json
```

`report` with one file prints the summary, which counters were readable and how the numbers are decided. With two files it prints each side, the percent change and the spread of the frame times. `html` writes a self contained page next to the file: a frame time strip chart with the refresh interval line, CPU per core, temperature with throttle marks, CPU clock, and the scenario steps as dashed markers. It is plain inline SVG with no script and no network. Settings, System, Benchmark shows the last run's headline and the path.

## Files

`bench-<unix time>.json` is the summary, the scenario markers and the per second counters. `bench-<unix time>.csv` has one row per frame: frame index, time, step, scene build ms, renderer encode and submit ms, wait for present ms, total frame ms, GPU ms, quality level, quads, glyph runs, blur passes, and for the player the decoder, hardware flag, source and decoded size, source and current fps, frames decoded, dropped, late, pull ms, upload ms and decode queue depth.

Both files are written every 10 s while the run goes, so a crash keeps the data (the json is marked as not finished). The in memory ring holds the last 400000 frames, the csv keeps every frame.

On a window run the frame time is the gap between two presented frames, so it includes vsync. Build time is the scene build in `App::paint`, encode is the renderer's own CPU time, present is the time to acquire the next surface texture. In a headless run total is build plus encode plus the wait for the queue to drain, and the GPU column is that wait. A window run leaves the GPU column empty. `--bench-passes` (window or headless) turns on wgpu timestamp queries, records the GPU time of each render pass in a `passes` column of the csv (`name=ms;name=ms`), and adds a per pass table to `report` and a table to the html page. Without it the renderer does not request the timestamp feature. The report also prints the megapixels and quad count each draw kind covers per frame. `--bench-scale S` (0.25 to 1) pins the render scale of the scene target for a run.

## Counters read

All read only, from `/proc` and `/sys`, no `vcgencmd`, no root. A source that is missing is shown as not read in the report.

| Counter | Source |
|---|---|
| CPU use per core | `/proc/stat` deltas |
| load, runnable tasks | `/proc/loadavg` |
| memory available, swap used | `/proc/meminfo` |
| CPU clock per cpufreq policy | `/sys/devices/system/cpu/cpufreq/policy*/scaling_cur_freq`, else per cpu |
| SoC temperature | `/sys/class/thermal/thermal_zone0/temp` |
| throttle flags | `/sys/devices/platform/soc/soc:firmware/get_throttled` |
| undervoltage | hwmon `rpi_volt` `in0_lcd_alarm` |
| GPU clock | `/sys/class/devfreq/*` named v3d or gpu, when the kernel has one |
| GPU busy | `drm-engine-*` counters in `/proc/<pid>/fdinfo`, when the driver writes them |
| DRM mode | first mode of the connected connector in `/sys/class/drm` |
| link | the hdmi state file the hdmi unit writes |
| top three processes and busiest threads | `/proc/<pid>/stat` and `/proc/<pid>/task/*/stat`, names only |

The v3d `v3d_ident` and busy files in debugfs need root and are not read.

## What is shown working and what only means something on the Pi

Shown working on a desktop with lavapipe, headless, with a real H.264 file played through the player scenario and with the `both` scenario: the scenario runner and all its steps, the per frame and per second recording, the checkpoints, the decoder name and hardware flag (on that desktop GStreamer picked `nvh264dec`, the NVIDIA decoder, so "hardware" there says nothing about the Pi), source and decoded size, source and decoded fps, frames decoded, dropped and late, pull and upload times, decode queue depth, per core CPU use, load, memory, CPU clock, the DRM mode, the top processes and threads, the summary with its bound sentence, `report`, `html`, and the Settings row.

Only meaningful on the Pi, and read there for the first time: the temperature, the throttle flags, the undervoltage alarm, the GPU clock and GPU busy, the hdmi state link, and the refresh interval taken from the real display mode. On a desktop these show as not read in the report. A run on the box is also the first time the decoder name can be hardware HEVC through the stateless V4L2 decoder or software `avdec_h264`.

## How the summary decides

Nothing is a fixed threshold. The budget is the display refresh interval, read from the hdmi state file or the monitor mode and printed at the top of every report.

- p50, p95, p99 and max are nearest rank percentiles of the total frame time. Over budget is the share of frames above the refresh interval.
- Thermal bound: the firmware throttle flags (the four "now" bits) or the undervoltage alarm were set in a sample.
- Decode bound: the busiest thread of the process used a whole core (99 percent or more) and the decoded rate was below the source rate. Without per thread data the mean of all cores must be that high. The sentence names the decoder, its decoded and source rates and the pull time.
- Render bound: mean scene build plus encode time is above the refresh interval.
- Present bound: frames went over budget and the wait for present is larger than build plus encode.
- Dropped percent is dropped over decoded plus dropped, from the frame scheduler.

Hardware or software comes from lumina's decode path, the same reading as the playback info panel (`hwmedia:nvidia on GPU 1` or `ffmpeg software`). Runs recorded before the move to FFmpeg name GStreamer elements such as `avdec_h264`, and the summary still reads them.

## Reference numbers from a desktop

These come from the headless run on a desktop CPU with lavapipe, software Vulkan. They are NOT the Pi's numbers and say nothing about it. They only show that the tooling works and how the cost moves with size and quality. Scenario `menus`, 48 thread desktop, release build.

| Size, budget | Quality | fps | p50 ms | p95 ms | p99 ms | over budget |
|---|---|---|---|---|---|---|
| 3840x1080 at 120 Hz | High | 76 | 12.8 | 17.0 | 24.8 | 98.9% |
| 3840x1080 at 120 Hz | Medium | 89 | 11.0 | 15.3 | 21.0 | 81.1% |
| 3840x1080 at 120 Hz | Low | 87 | 11.1 | 15.7 | 21.8 | 84.4% |
| 1920x1080 at 60 Hz | High | 106 | 8.7 | 13.0 | 21.4 | 2.4% |
| 1920x1080 at 60 Hz | Medium | 112 | 8.0 | 14.5 | 20.9 | 2.4% |
| 1920x1080 at 60 Hz | Low | 122 | 7.6 | 11.7 | 15.8 | 0.7% |

Every one of these runs is classed present bound: the CPU work in scene build and encode stays under half a millisecond while the wait for the software GPU to finish takes 8 to 12 ms. On this machine the scene itself, mostly the blur passes and the wide target, is what the frame time is made of. The steepest step is scrolling Home down. The Pi has a real GPU, so these only say how the scene cost scales (twice the pixels costs about 1.5 times the time) and where to look first on the box.
