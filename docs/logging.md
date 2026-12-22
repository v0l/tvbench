# Logging

Every crate logs through the `log` crate. One logger, `flexi_logger` configured by `tv_app::logging::init_logging`, is installed at the start of `main` on every platform. It writes each line to the console (stderr) and to a log file. Library code never calls `println!` or `eprintln!`; command output from `tvbench config`, `tvbench db` and `tvbench log` is the only thing printed.

## Where the file is

`<config dir>/logs/tvbench.log`, next to `config.db`. The config dir comes from `tv_store::paths::config_dir`, so tests that set `TVBENCH_CONFIG_DIR` (or run under cargo) never touch a real log.

| Platform | File |
|---|---|
| Linux desktop | `~/.config/tvbench/logs/tvbench.log` |
| Pi image | `/data/tvbench/config/logs/tvbench.log` (Buildroot) or `/var/lib/tvbench/config/logs/tvbench.log` (Debian) |
| webOS | `logs/tvbench.log` in the app's config directory, the same file the window lines go to; there is no separate `webos.log` any more |
| iOS | `logs/tvbench.log` under the app's config directory in its sandbox; the console copy goes to stderr, which Xcode and `log stream` show for the app process |

`tvbench log path` prints it. Settings, System and updates, Logs shows it with its size and has a Copy path button.

## Line format

```
2026-12-12T18:03:11.123Z INFO tv_app::playback [main] first frame after 412 ms
```

UTC time to the millisecond, level, the module the line came from, the thread name, the message. The console uses the same format. There is no colour in either.

## Levels

| Level | Used for |
|---|---|
| error | something the user can see is broken: playback failed, a database would not open, a panic |
| warn | recovered or degraded: a source failed and was skipped, software decode fallback, a stall, a 429, a rejected request, a write that did not happen |
| info | lifecycle and decisions: start and stop, the startup block, databases opened and migrated, providers created, screens, playback open, start, first frame and stop, scan start, each transponder and finish, guide steps, update checks, network changes |
| debug | detail: home rows per provider, metadata requests (host, status, ms), image fetch and decode times, tracks, Back, setting saves, programme titles |
| trace | per frame and per key: key events, pointer, surface acquire timeouts, image cache hits; off by default |

## Choosing the level

The `tvbench config`, `db` and `log` commands write no file and show only warnings and errors on stderr, so their output stays clean; `RUST_LOG` still applies to them.

The default is `warn` for dependencies and `info` for the tvbench crates and the player (`tvbench`, `tv_app`, `tv_core`, `tv_providers`, `tv_store`, `tv_update`, `lumina_video_core`). The player is lumina's, so its open, route and audio lines are at `info` by default (measured 22 Dec: 12 lines, 1.6 KB per play, none while browsing). The filter is picked in this order, the first one set wins:

1. `TVBENCH_LOG`, then `RUST_LOG`, the standard filter syntax, for example `RUST_LOG=tv_app=debug` or `RUST_LOG=info,wgpu_core=warn`.
2. `TVBENCH_TRACE`, the older variable, read the same way when the others are unset.
3. The saved setting `log_level` in `config.db`: `info`, `debug` or `trace` (each applies to the tvbench crates and the player and keeps other dependencies at `warn`), or a whole filter string. `tvbench log level debug` and Settings, System and updates, Logs, Level change it. Settings applies it at once; the CLI applies from the next start.

Dependencies log through the same logger, so `RUST_LOG=hwmedia=debug` or `RUST_LOG=lumina_video_core=debug` shows more of what those crates say, in the same file (lumina logs with `tracing`, whose `log` feature is on in this tree). The pinned lumina and hwmedia crates are not edited here.

`TVBENCH_TRACE_LOOP` still turns on the per frame `loop`, `slow_frame`, `slow_gap` and `audio-health` lines; they are written at info so they show at the default level while it is set. Every play logs an `av-offset` line every 5 seconds: per second, the mean of audio presentation minus video presentation for each frame shown (video PTS against the audio clock, which is samples written minus the frames still queued in the ALSA device), so a positive number means the sound comes after the picture.

## What a log starts with

Every start writes this block at info before anything else:

- `tvbench <version> (<git sha>) starting`
- the platform: OS, CPU architecture, the OS release and kernel, the CPU count
- the config dir and the data (image cache) dir
- the log filter in force
- the GPU adapter name, backend and driver, and the display size, scale and kiosk flag (window path), or the DRM card and scanout path (direct path), or the webOS window, modes and adapter
- `opened config.db at schema N`, `opened library.db at schema N` and any migration
- one line per provider created or not created
- the decoder candidates and the screen the app boots to

## Rotation

The file is cut when it would pass the rotate size, and the finished file is renamed `tvbench_r<date>_<time>.log` while `tvbench.log` starts again. Older `tvbench.log` and `tvbench.log.N` files are renamed into this scheme at the first start.

Which number is a measurement, which is a setting, which is read at run time:

| Number | Kind | Where it comes from |
|---|---|---|
| `MEASURED.bytes_per_minute` (4506) and `lines_per_minute` (45) | measurement | the `menus` bench scenario run five times with the real binary at the default level: 4056 to 4506 bytes and 40 to 45 lines a minute; the declared value is the top of that spread, and `the_measured_volume_is_the_menus_run_re_measured_within_its_observed_spread` runs it again three times and fails above it |
| free space | run time reading | `statvfs` on the volume that holds the log directory, read at every start (`free_bytes`) |
| `log_cover_minutes` | setting, default 150 | how long one file should cover; 150 minutes is the length of a long film, so one problem during a film sits in one file. Change it with `tvbench config set log_cover_minutes N` |
| `log_share_percent` | setting, default 2 | the share of the log volume's free space the whole log may take. Change it with `tvbench config set log_share_percent N` |

The rotate size is the measured bytes a minute times the covered minutes, cut down so two files fit in the allowed share. The number of kept files is the allowed share (free space times the share) divided by the rotate size, never below 2 (`MIN_KEEP_FILES`, the current file and one to read while it is cut). `budget` in `logging.rs` is that one formula and `the_log_budget_follows_the_free_space_the_share_and_the_covered_minutes` covers a roomy, a tight and a tiny volume and an unreadable one.

The playback part of the log was not re-measured here: the headless player stalls on the build host, so the bench item never produced frames.

## Repeated lines

There is no repeat limiter. The 1700 lines in 120 s guide flood and the 118762 underrun lines on the Pi came from bugs fixed at their source, and lumina now reports stalls as one summary line a report interval. The file budget above holds whatever one flood writes: the oldest file is deleted first.

## Writing without stalling the UI

A disabled line (for example trace at the default level) costs one atomic load. Enabled lines are formatted on the calling thread and sent to the `flexi_logger-async_file_log_writer` thread (`WriteMode::AsyncWith`), which does the file writing and the rotation, so a slow disk never blocks the render thread. The buffer is flushed every second (`FLUSH_EVERY`) and on exit. The panic hook writes the panic message, place and backtrace at error and shuts the logger down (which flushes it) before the process goes on to abort, so a crash keeps its last lines. On webOS and iOS the existing panic behaviour (the diag `panic.txt` when `TVBENCH_DIAG_DIR` is set, then the default hook) still runs after that.

## What is never written

`tv_core::redact::redact` runs over every message before it reaches the console, the file, the CLI or the Logs panel:

- URLs keep their scheme, host, port and path; user and password before the `@` become `*`; query values whose key is a secret (`token`, `api_key`, `password`, `username`, anything ending in `token` or `password`, and the rest of the list in `redact.rs`) become `*`; Xtream style `/live/USER/PASS/` path parts become `*`.
- `Bearer`, `Basic` and `MediaBrowser` header values, and `key=value` or `key: value` pairs with a secret key, become `*`.

On top of that the code does not log: provider passwords, tokens or API keys (only the host of a provider), the full path of a media file (`tv_core::redact::place` gives the host or the file name), and programme or item titles at info (titles are at debug).

A test runs a fake journey (Home, Library, Live, Settings, a live channel and the Logs panel) with a config holding canary values for an Xtream user and password, a Jellyfin token, a TMDB key and a playlist name, at trace, and fails when any canary is in the file or in the panel.

## Asking a user for a log

1. Settings, System and updates, Logs, Level: Debug. Or on a box with ssh: `tvbench log level debug`, then restart the app.
2. Make the problem happen again.
3. `tvbench log export > tvbench-log.txt`, or Settings, System and updates, Logs, Show the last 200 lines, or copy the files in `logs/`.
4. Set the level back to Info.

## Reading a log

Start at the last `tvbench ... starting` block. A start with no `tvbench stopped` line before the next start means the app died: look for an `ERROR tv_app::diag` panic line, a `gpu device lost` line, or a `dropped N lines` warning. Errors and warnings are easy to find with `grep -E ' (ERROR|WARN) '`.
