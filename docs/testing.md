# Testing

## Run

The runner is [cargo-nextest](https://nexte.st) (`cargo install --locked cargo-nextest`). Each test runs in its own process, so process wide state (a global, a registry, an env var) never leaks between tests and no test needs `--test-threads=1`.

```
scripts/ci-local --fast   # logic crates, the tv-app lib and the layout and navigation tests
scripts/ci-local          # fmt, clippy, every test, doc tests, the time budget, docs and boot unit checks
cargo nextest run -p tv-app
cargo nextest run -p tv-app --test player bench_run::
```

Do not run `cargo test -- --test-threads=1`. Plain `cargo test` still works after `source scripts/test-env.sh`, but it runs all the tests of a binary in one process.

`.config/nextest.toml` holds the setup:

- A setup script, `scripts/test-env.sh`, gives every test `TVBENCH_DECODE=software`, so no test decodes on a desktop GPU (which may be the display GPU or busy with other work, and whose decoder can crash at process exit), and sets the lavapipe variables below when they are unset.
- `slow-timeout` marks a test slow after 30 s and kills it after 60 s, so the one minute rule fails the run instead of being a guideline.
- The `media` test group holds the decoder and player tests (the `desktop` and `radio_live` binaries and the probe modules of the tv-app lib). It runs at most 20 at once: the heaviest of them (a 4K HEVC cut) peaks at 0.6 GB, so 20 fit a 12 GB cap. The median test process peaks at 5 MB and the 90th percentile at 130 MB, so the light tests use every core.
- Retries are off in every profile. A test that fails sometimes is fixed, not retried.
- The `ci` profile is what CI and `scripts/ci-local` run.
- The `slow` profile runs the ignored tests that need real hardware or an idle machine: `cargo nextest run -P slow --run-ignored only`. The real GPU decoder tests run through `scripts/test-gpu1.sh`, which takes GPU 1 through `gpu-run` when it exists, clears `TVBENCH_DECODE` and sets `TVBENCH_REAL_DECODE=1`, so a test never decodes on the display GPU. `real_decode_attempts` skips unless `TVBENCH_REAL_DECODE` is set: run it with `cargo nextest run -P slow -p tv-app --test desktop real_decode_attempts::`.

A new test file needs one `#[path = "../name.rs"] mod name;` line in a group file under `crates/<crate>/tests/groups/`. The guard test `files::every_test_file_is_in_one_group_or_its_own_target` names a file that is in no group.

## The time limit

A test never passes or fails on a literal time. Wait for a state or a counter, or derive the bound from what the same run measured (the `WakeupSampler` in `tests/common/wakeup.rs` reports the host wake lateness over the test window). `scripts/check-test-time.sh` fails when a test assert compares against a literal `Duration` or a literal millisecond count and the line is not in `scripts/test-time-baseline.txt`; the baseline lists the members still to convert and only shrinks. `scripts/list-wall-clock-tests.sh` lists every test function that touches a clock, a sleep, a poll or a long frame loop.

The whole workspace run must stay under 10 minutes and every single test under 1 minute. That is a ceiling, not a target: a change makes the suite faster or no slower, and a new test that costs seconds needs a reason. `scripts/check-test-budget.sh` reads the nextest JUnit file and fails when the run wall time passes 10 minutes, when one test passes 1 minute, or when an area passes its budget below. An area budget is the wall time a developer waits when the area's nextest filter runs alone, the median of 3 runs, and no test in it may pass 1 minute. Summed test seconds are not used: they grow with the parallel tests and with host load. Each budget is the median wall time on clean main plus a margin of the larger of twice the spread (slowest minus fastest run) of the 3 measuring runs and half the median (a spread of 0 s on an idle host says nothing about a busy one), rounded up to a whole second; the median and the spread are written in the table. `scripts/check-test-budget.sh --only Navigation` checks one area, `--junit FILE` checks the whole run wall time and the per test limit of a nextest JUnit file.

| Area | Filter | Budget | Median on main | Spread of 3 runs |
|---|---|---|---|---|
| Decoders and players | `binary_id(tv-app::desktop) \| binary_id(tv-app::radio_live) \| (binary_id(=tv-app) & test(/^(audio_probe\|decoder_probe\|platform\|colour_probe\|scan_probe\|radio_player)::/))` | 19s | 12.3s | 0.9s |
| Layout | `binary_id(tv-app::layout)` | 48s | 29.4s | 9.1s |
| Navigation | `binary_id(tv-app::navigation)` | 62s | 36.4s | 12.8s |
| Player UI | `binary_id(tv-app::player)` | 27s | 18.0s | 1.0s |
| Live TV | `binary_id(tv-app::live)` | 21s | 13.7s | 0.7s |
| Library | `binary_id(tv-app::library)` | 19s | 12.2s | 3.1s |
| System | `binary_id(tv-app::system)` | 11s | 6.7s | 1.0s |
| tv-app lib | `binary_id(=tv-app) & not test(/^(audio_probe\|decoder_probe\|platform\|colour_probe\|scan_probe\|radio_player)::/)` | 4s | 2.3s | 0.0s |
| Providers | `package(tv-providers)` | 10s | 6.1s | 0.0s |
| Store | `package(tv-store)` | 28s | 18.1s | 3.6s |
| Core | `package(tv-core)` | 15s | 9.5s | 2.5s |
| Update | `package(tv-update)` | 5s | 3.0s | 0.0s |

Tests drive `App` in process with synthetic events (`App::input`, `App::press`), a fake player, a fake provider (the Demo and stress libraries) and explicit instants (`Playback::tick_at`), and assert on app state and layout boxes (`player_hits`, `measured_text_boxes`, `panel_rects`), not on screenshots, sleeps or a real sway or server. Nothing may depend on driving the real binary. A test that plays real media waits on player events (a position, a decoded frame) with a deadline, never on a fixed sleep, and never judges a rate against wall time: those checks live in the `slow` profile.

## Software Vulkan

Tests that draw use software Vulkan, so no GPU is needed. `scripts/test-env.sh` sets both variables when they are unset:

```
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json
export __EGL_VENDOR_LIBRARY_FILENAMES=/nonexistent
```

The second variable hides the GL adapter of a desktop GPU. Without it wgpu can pick that adapter instead of lavapipe and every drawing test fails with `Parent device is lost`.

The scripts in `tools/` (`walk.sh`, `inputwalk.sh`, `setupwalk.sh`, `clipwalk.sh`, `playerwalk.sh`) drive the real binary in a private sway. They poll and retry, take far longer than the limit, and are manual tools for looking at the app. No test or report depends on them.

## What needs what

| Kind | Needs | Examples |
|---|---|---|
| Unit and in process tests | nothing | `tv-core`, `tv-update`, `tv-app/tests` |
| Drawing tests | lavapipe | `glass_bench_render` golden, `stress_layout`, `player_flow` |
| Real server tests | a Jellyfin container you start on a spare port with ffmpeg `testsrc` media, never someone else's | `tv-providers/tests/jellyfin.rs` and `tv-app/tests/jellyfin_app.rs` read `TVBENCH_JELLYFIN_URL`, `TVBENCH_JELLYFIN_USER`, `TVBENCH_JELLYFIN_PASSWORD` |
| Bundle tests | `rauc` and `squashfs-tools` | `tv-update/tests/rollback.rs`, CI job `bundle` |
| Image script tests | bash | `scripts/test-boot-units.sh`, `check-cec.sh`, `check-ssh.sh`, `check-modules.sh` |
| Image build and qemu boot | hours of build time, qemu | [image.md](image.md) |
| Hardware | a Pi 5 and a TV | no test runs it, results go in [status.md](status.md) |

## Window sizes

tvbench is a fullscreen TV app that also runs in a window or on a tablet. Every UI change is checked at all eight sizes in `tv_app::scenes::SIZES`:

| Size | Shape |
|---|---|
| 1280x720 | 720p, the smallest supported |
| 1366x768 | laptop |
| 1920x1080 | 1080p, the design canvas |
| 2560x1440 | 1440p |
| 3840x2160 | 2160p |
| 5120x1440 | ultrawide |
| 1080x1920 | portrait |
| 1280x800 | tablet |

A desktop only or 1080p only check is not done.

## Layout tests use awkward data

`Demo::stress()` (provider type `stress`, `App::stress()`) adds a 120 character title, a title with no spaces, CJK and accented titles, 2000 character overviews, a show with 30 seasons, a season with 100 episodes, and items with no artwork, year or runtime.

- `tests/stress_layout.rs` runs every scene in `tv_app::scenes::scenes()` and every player state in `scenes::PLAYER_SCENES` at every size and fails on any text outside the window or any two overlapping text boxes. Text is measured with the real shaper.
- `tests/layout.rs` and `tests/row_layout.rs` cover the Demo library and the setup screens at every size.
- `tests/state_layout.rs` is the state rule: every layout test covers focus, hover, press and the animation frames, not only the settled unfocused frame. For each screen it walks the focus with real keys, hovers and presses every focus cell with the pointer, and checks text overlaps on frames 0, 1, 2, 4, 8 and settled, at every size plus 390x844 and 412x900. The count of hovered cells must equal the screen's focus cell count, so a screen that reports no cells fails. A screen missing from the entry list fails the registry guard. Set `TVBENCH_SHOTS` to write the focused and hovered card stills.
- `tests/player_flow.rs` runs the movie, episode and credits flows at every size and asserts the skip and next episode cards stay in the window.

## Input

`tv-core/src/input_tests.rs` feeds winit free events to `Input` and checks the commands: hover, click, wheel, tab order, Home, End, pages, text, CJK, emoji, IME, pointer hiding, last device wins, touch tap, drag, inertia and long press. `text_field_tests.rs` covers editing. `tv-app/tests/input.rs` drives a painted `App` with real slot rectangles, and `tests/player_pointer.rs` covers the player overlay with pointer and touch.

## Screenshots

Screenshots are test output and are not committed. `scripts/shots.sh [DIR]` regenerates them into `out/shots` (gitignored) with `appshots`, `setupshots`, `layoutshots` and `readmeshots`, headless on lavapipe, and the USB maker stills into `target/shots`. `SHOTS_SIZE` and `SHOTS_LAYOUT_SIZE` narrow the sizes.

`layoutshots OUT [WxH] [scene]` renders every scene at every size and prints each violation. It uses the stress library, or a real Jellyfin when the `TVBENCH_JELLYFIN_*` variables are set. Read the pictures for each size.

The pictures in the top level README are in `docs/media` and come from `appshots`, `readmeshots` and `setupshots`. `tour.gif` is every second frame of `seq_row_scroll`, `seq_home_focus` and `seq_open_details` from `appshots transitions`, at 960x540 and 15 fps. Replace them only when the look changes, and keep each under 500 KB (`scripts/check-docs.sh` enforces it).

The only committed reference images are the golden render in the glass_bench repository.
