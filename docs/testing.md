# Testing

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

The list lives in `tv_app::scenes::SIZES`. A desktop only or 1080p only check is not done.

## Layout tests use awkward data

The Demo library is short and tidy, so it hides the faults real servers show. `Demo::stress()` (provider type `stress`, `App::stress()`) adds a 120 character title, a title with no spaces, CJK and accented titles, 2000 character overviews, a show with 30 seasons and a season with 100 episodes, and items with no artwork, no year or no runtime.

- `tests/stress_layout.rs` runs every scene in `tv_app::scenes::scenes()` (Home, Movies, Shows, Library, Search with a long query, Settings, details of a movie, a show, a season and an episode) at every size and fails on any text outside the window or any two text boxes that overlap. Text is measured with the real shaper, not estimated.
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

`tools/inputwalk.sh SIZE mouse|keys` walks the real binary in a private sway on lavapipe with `hsway` pointer and key injection and saves a screenshot per step. Read the pictures at 1366x768, 1920x1080 and 2560x1440 as well as the sizes above. `hsway-input type` goes through a virtual keyboard, so CJK text arrives as key text; IME composition itself is covered by the unit tests because the private sway has no input method.

## Real Jellyfin

Start your own container on a spare port with generated media (ffmpeg `testsrc`), never the owner's containers, and remove it afterwards. `crates/tv-providers/tests/jellyfin.rs` and `crates/tv-app/tests/jellyfin_app.rs` read `TVBENCH_JELLYFIN_URL`, `TVBENCH_JELLYFIN_USER` and `TVBENCH_JELLYFIN_PASSWORD`.
