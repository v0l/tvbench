# Testing

## Run

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
scripts/test-boot-units.sh
scripts/check-docs.sh
```

Tests that draw use software Vulkan, so no GPU is needed:

```
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json
export __EGL_VENDOR_LIBRARY_FILENAMES=/nonexistent
```

The second variable hides the GL adapter of a desktop GPU. Without it wgpu can pick that adapter instead of lavapipe and every drawing test fails with `Parent device is lost`.

## The time limit

No test, script or check may take more than 10 minutes in total, and each single test must finish in under 1 minute. The whole workspace run takes about a minute on a desktop. Tests drive `App` in process with synthetic events (`App::input`, `App::press`), a fake player, a fake provider (the Demo and stress libraries) and explicit instants (`Playback::tick_at`), and assert on app state and layout boxes (`player_hits`, `measured_text_boxes`, `panel_rects`), not on screenshots, sleeps or a real sway or server. Nothing may depend on driving the real binary.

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
