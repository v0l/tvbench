# Logging

Every crate logs through the `log` crate. One logger, `tv_app::app_log`, is installed at the start of `main` on every platform. It writes each line to the console (stderr) and to a log file. Library code never calls `println!` or `eprintln!`; command output from `tvbench config`, `tvbench db` and `tvbench log` is the only thing printed.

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

The default is `warn` for dependencies and `info` for the tvbench crates (`tvbench`, `tv_app`, `tv_core`, `tv_providers`, `tv_store`, `tv_update`). The filter is picked in this order, the first one set wins:

1. `RUST_LOG`, the standard env_logger filter, for example `RUST_LOG=tv_app=debug` or `RUST_LOG=info,wgpu_core=warn`.
2. `TVBENCH_TRACE`, the older variable, read the same way when `RUST_LOG` is unset.
3. The saved setting `log_level` in `config.db`: `info`, `debug` or `trace` (each applies to the tvbench crates and keeps dependencies at `warn`), or a whole filter string. `tvbench log level debug` and Settings, System and updates, Logs, Level change it. Settings applies it at once; the CLI applies from the next start.

Dependencies log through the same logger, so `RUST_LOG=hwmedia=debug` or `RUST_LOG=lumina_video_core=debug` shows what those crates say, in the same file (lumina logs with `tracing`, whose `log` feature is on in this tree). The pinned lumina and hwmedia crates are not edited here.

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

The file is cut when it would pass 4 MiB (`ROTATE_BYTES`): `tvbench.log` becomes `tvbench.log.1`, `.1` becomes `.2`, and so on; 5 files are kept (`KEEP_FILES`), so the log never takes more than 20 MiB.

How those numbers were chosen. A busy session was measured with the real binary on the software renderer: the `both` benchmark scenario (Home rows, Details, Live, Settings, Search typing, then 30 s of playback of `tests/data/bench_clip.mp4`), 84 s in all. At the default level it wrote 204 lines and 22.7 KB per minute; with the tvbench crates at debug, 245 lines and 27.9 KB per minute. Menus alone are much quieter (31 lines and 2.8 KB per minute at info, 35 lines and 3.2 KB at debug); playback is what fills the log, and 280 of the 344 debug lines were `lumina_video_core::sync_metrics` underrun and stall warnings from the software decode on that host. Storage on the boxes: the Pi keeps state on its data partition on the SD card and the TV has 3.9 GB free on `/media` with a 966 MB `/var` overlay and a 986 MB `/tmp` tmpfs ([webos.md](webos.md)). The log is never put in tmpfs, so it survives the restart that follows a crash. One 4 MiB file holds about 2.5 hours of busy playback at debug (4 MiB at 27.9 KB per minute is 150 minutes), so a whole evening's problem is in the current file and the one before it. Five files, 20 MiB, are about 12 hours of busy debug playback and 0.5 percent of the TV's free space, two thirds of the 30 MB the ipk itself is allowed. At the busiest measured rate the log writes about 40 MB a day of continuous playback, appended in 64 KiB blocks, which is small next to what the image cache and the guide write on the same card.

## Repeated lines

A line whose text matches an earlier one from the same module apart from its digits (`Buffer underrun #41 at t=...`, `Decode stall #41`) is written at most `REPEATS_PER_SECOND` times a second. The first such line of the next second carries a `N more like "..." in the last second` line before it, so nothing is lost but the copies.

How the rate was chosen. The budget is the 4 rotated files, 16 MiB, so the current file can be cut at any moment and 30 minutes are still kept. On the Pi, a 48 minute live playback wrote 503 ordinary lines, 82.8 KB (1.7 KB a minute, 165 bytes a line), next to 118762 underrun and stall lines (112 bytes a line, 41 a second) that filled 20 MiB in under an hour. Allowing up to 4 messages flooding at once with 160 byte lines for 1800 seconds gives 16777216 / (4 x 160 x 1800) = 14 lines a second for each. That is at most 16.1 MB in 30 minutes for the flood plus 51 KB of ordinary lines, inside the 16 MiB. `the_repeat_rate_keeps_thirty_minutes_in_the_file_budget` checks the sum.

## Writing without stalling the UI

A disabled line (for example trace at the default level) costs one atomic load: a test runs 100000 trace calls through the disabled path and compares the total with one 60 Hz frame. Enabled lines are formatted on the calling thread and handed over a bounded queue (4096 lines) to one `log-writer` thread that owns a 64 KiB buffered writer, so a slow disk never blocks the render thread. When the queue is three quarters full, debug and trace lines are dropped first; when it is full, any line is dropped. The writer then writes `dropped N lines` at warn. The buffer is flushed at least once a second, at once after any warn or error line, and on exit. The panic hook writes the panic message, place and backtrace at error and waits for the flush before the process goes on to abort, so a crash keeps its last lines. On webOS and iOS the existing panic behaviour (the diag `panic.txt` when `TVBENCH_DIAG_DIR` is set, then the default hook) still runs after that.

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
