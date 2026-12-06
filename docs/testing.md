# Testing

## The time limit

No test, script or check may take more than 10 minutes in total, and each single test must finish in under 1 minute. The full run (`cargo test --workspace` plus the layout checks in `stress_layout.rs`) takes about 40 seconds on the desktop with no server, about 55 seconds with the Jellyfin variables set. Nothing in the suite or in a report may depend on driving the real binary: tests drive `App` in process with synthetic events (`App::input`, `App::press`), a fake player, a fake provider (the Demo and stress libraries) and explicit instants (`Playback::tick_at`), and assert on app state and on layout boxes (`player_hits`, `measured_text_boxes`, `panel_rects`), not on screenshots, sleeps or a real mpv, sway or server.

The walk scripts in `tools/` (`walk.sh`, `inputwalk.sh`, `setupwalk.sh`, `clipwalk.sh`, `playerwalk.sh` with its `*.steps` files) drive the real binary in a private sway and are manual tools for looking at the app. They poll, wait and retry, so they take far longer than the limit and no test or report depends on them.

## Window sizes: the standing rule

tvbench is a fullscreen TV app first and also runs in a desktop window or on a tablet. Every UI change is rendered and read at all of these window sizes, not one or two:

| Size | Shape |
|---|---|
| 1280x720 | 720p, the smallest supported |
| 1366x768 | common laptop screen |
| 1920x1080 | 1080p, the design canvas |
| 2560x1440 | 1440p |
| 3840x2160 | 2160p |
| 5120x1440 | ultrawide |
| 1080x1920 | portrait window |
| 1280x800 | tablet |

The list lives in `tv_app::scenes::SIZES`. A desktop only or 1080p only check is not done. The in process player tests in `tests/player_flow.rs` run the movie, episode and credits flows at every size in the list and assert the skip and next episode cards stay inside the window.

## Layout tests use awkward data

The Demo library is short and tidy, so it hides the faults real servers show. `Demo::stress()` (provider type `stress`, `App::stress()`) adds a 120 character title, a title with no spaces, CJK and accented titles, 2000 character overviews, a show with 30 seasons and a season with 100 episodes, and items with no artwork, no year or no runtime.

- `tests/stress_layout.rs` runs every scene in `tv_app::scenes::scenes()` (Home, Movies, Shows, Library, Search with a long query, Settings, details of a movie, a show, a season and an episode) at every size and fails on any text outside the window or any two text boxes that overlap. Text is measured with the real shaper, not estimated.
- The same test also runs every player overlay state in `scenes::PLAYER_SCENES` (see `docs/player.md`), including `player_scrub_thumb`, `settings_subtitles`, `player_subtitle_cjk` and `player_subtitle_arabic`.
- `tests/layout.rs` and `tests/row_layout.rs` cover the Demo library and the setup screens at every size.

## Screenshots

`layoutshots OUT [WxH] [scene]` renders every scene at every size to PNG and prints each violation. It uses the stress library, or a real Jellyfin when `TVBENCH_JELLYFIN_URL`, `TVBENCH_JELLYFIN_USER` and `TVBENCH_JELLYFIN_PASSWORD` are set. Read the pictures for each size. Run headless on lavapipe:

```
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
__EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json \
cargo run -p tv-app --bin layoutshots -- out/layout
```

`setupshots` does the same for the first boot and sign in screens.

## Input

The input layer is tested without a window. `tv-core/src/input_tests.rs` feeds winit free events to `Input` and checks the commands: hover, click and double click, wheel and shift wheel targets, tab order, Home, End and pages, fullscreen and quit keys, text, CJK, emoji and IME, pointer hiding, last device wins, touch tap, drag, inertia and long press. `text_field_tests.rs` covers editing (insert, delete, selection, word jumps, clipboard, IME preedit and commit, CJK, emoji, masking). `tv-app/tests/input.rs` drives a painted `App` with real slot rectangles.

`tools/inputwalk.sh SIZE mouse|keys|playermouse|playerkeys` is a manual tool: it walks the real binary in a private sway on lavapipe with `hsway` pointer and key injection and saves a screenshot per step. `hsway-input type` goes through a virtual keyboard, so CJK text arrives as key text; IME composition itself is covered by the unit tests because the private sway has no input method. The player overlay is covered in process by `tests/player_pointer.rs` (hover, chips, menus, skip card, next card, touch, a seek bar drag over many frames that must commit where the button is released) and `tests/player_flow.rs`.

## Merging the player branch with the input layer

A dry run of `git merge-tree` between this branch and `issue-1948-player-on-lumina-video-with-a-full-overl` conflicts in `Cargo.lock`, `crates/tv-app/src/scenes.rs` and `crates/tv-app/src/view_settings.rs`. `crates/tv-app/src/app.rs`, `Cargo.toml` and `lib.rs` also change on both sides and merge or conflict by hunk. Steps for the player worker, after merging main into the player branch:

1. `Cargo.lock`: take the player side, then run `cargo update -p tv-core -p tv-app --offline` so the new `unicode-segmentation`, `arboard` and `wl-clipboard-rs` entries appear.
2. `Cargo.toml` and `lib.rs`: keep both lists. Input adds `arboard` to tv-app and `unicode-segmentation` to tv-core, and the modules `clipboard`, `pointer` and `text_widget` in tv-app and `input` and `text_field` in tv-core.
3. `scenes.rs`: keep both sets of `Step` variants and both lists of scenes. Input adds `KeyHintsHome`, `KeyHintsSearch`, `HoverCard` and `ScrollIndicator`, with arms in `enter` that use `App::input` and `hold_input_overlays`.
4. `view_settings.rs`: keep both new `Pref` variants and both fields of `Settings`. `Settings` now has a manual `Default` with `key_hints: true`, so add the player fields to that impl.
5. `app.rs`: both sides add fields to `App` and arms to `match`. Keep every field and add the player fields to the constructor next to `input`, `clipboard`, `hint_age`, `scroll_age`, `rehover`, `drag_field`, `fullscreen_toggle` and `hold_overlays`. The overlay arm in `paint` and the `playback_key` function belong to the player. Input only adds `self.input_tick(dt)` at the top of `step`, `ui::set_pointer_mode` in `paint`, and `paint_input_overlays` before the saver.
6. Keys: the player's `playback_key` matches `Key` exhaustively and keeps working because input never adds `Key` variants. Tab, Home, End and pages are `Nav` in `tv_core::focus`.

Pointer contract for the seek bar: while the player overlay is up, call `set_seek_bar(Some(SeekBar { x, y, w, h }))` on the translator each paint with the bar rectangle in window pixels, and `None` otherwise. The translator then emits `Command::Seek { fraction, released }` for a left press on the bar (with 14 px of slack), for the drag that follows and for a touch tap or drag on it, with `released: true` on the last one. Handle `Command::Seek` in `run` in `app/pointer_input.rs`, where it is currently a no-op arm: seek to `fraction * duration` and commit on `released`. Tests are `pressing_the_seek_bar_seeks_and_dragging_follows_the_pointer`, `a_press_off_the_seek_bar_is_a_normal_click_and_a_tap_on_it_seeks` and `without_a_seek_bar_nothing_seeks` in `tv-core/src/input_tests.rs`. `App::cursor_visible` already returns false while playback is active, so the cursor never shows over the video.

## Real Jellyfin

Start your own container on a spare port with generated media (ffmpeg `testsrc`), never the owner's containers, and remove it afterwards. `crates/tv-providers/tests/jellyfin.rs` and `crates/tv-app/tests/jellyfin_app.rs` read `TVBENCH_JELLYFIN_URL`, `TVBENCH_JELLYFIN_USER` and `TVBENCH_JELLYFIN_PASSWORD`.
