# Architecture

How the launcher is put together. Playback is in [player.md](player.md), providers in [providers.md](providers.md).

## Crates

| Crate | Holds |
|---|---|
| `tv-core` | media model, provider traits, registry, focus engine, input translation, setup state machine. No GPU code, so it is unit tested anywhere |
| `glass_bench_render` | the wgpu 2D renderer. One path draws to a scene texture, the window blits it and the offscreen path reads it back to a PNG |
| `tv-app` | winit event loop, screens, overlay, the `tvbench` binary and the screenshot tools. With the off by default `os` feature it also holds `tvbench-cec`, `tvbench-net`, the DRM launcher and the other OS management code, see [os-feature.md](os-feature.md) |
| `tv-providers` | Jellyfin, Emby, local folder, radio, DLNA and the out of process adapter |
| `tv-remote` | the phone remote service and its web page |
| `tv-update` | the A/B slot state machine and its tests |
| `tvbench-flash`, `tvbench-usb` | the card writer and its panel |

## Data flow

```
 remote, keyboard, mouse, touch, CEC
              |
        winit / evdev
              v
   glass_bench_core::input::Input  -->  Command
              v
            App  <---- jobs (worker threads) <---- Provider registry
              |                                        |
   views paint into a Scene                     Jellyfin, folder, DLNA, remote
              v
   glass_bench_render: one scene texture --> window surface or PNG
              ^
   video layer (lumina-video-core, drawn first)
```

No provider call runs on the UI thread. `jobs::Job` runs a closure on a worker thread with a request id, a timeout and a cancel token, and the app polls it each frame. Dropping a job cancels it. `HomeLoader` shows a skeleton at once and fills each row as its own job finishes. A single ordered `Reporter` thread sends progress, watched and favourite writes so they reach the server in order. `tests/app.rs` runs the real app against a provider that sleeps 300 to 600 ms per call and asserts no `App::step` takes longer than 50 ms.

## Render path

Window and GPU: winit and wgpu give one code path on Wayland (the kiosk), X11, macOS and Windows. wgpu runs on Mesa V3DV on the Pi 5. The scene is rendered into an `Rgba8Unorm` texture and blitted to the surface without the sRGB suffix, so window and PNG output match.

2D drawing is an own instanced renderer: one pipeline, one instance per primitive. The fragment shader computes a signed distance field for rounded rectangles, which gives crisp edges, rings, soft shadows and glows, plus gradients, textured quads and a shine band. Consecutive quads with one texture become one draw call. Clips and alpha are baked into each instance. vello was rejected because it needs compute shaders and a large storage budget that a Pi class driver handles poorly.

Blur: `snapshot_backdrop` builds a blurred copy of everything drawn so far at a reduced size (half, quarter, then an eighth, a sixteenth on low quality) with separable gaussian passes. `blurred_backdrop` draws it clipped to a rounded rectangle, which is the frosted glass of bars and panels. Cost is nearly independent of output size.

Textures get a full mip chain at upload (built on the CPU, alpha weighted) and are sampled trilinear with 4x anisotropy, which cut the edge error of minified posters by 3x to 8x against the unmipped version. MSAA is off at every quality level (`Quality::msaa_samples` is 1). Edge anti-aliasing is analytic: rounded rectangles, rings and posters take their coverage from the signed distance in the shader, one pixel wide, so it costs nothing and cannot be dropped by the auto ladder. The aligned edge error test in `render/tests/aa.rs` in glass_bench holds the same limits at High, Medium and Low. `msaa_override` stays for measurement. On llvmpipe at 1920x1080 the test scene took 9.5 ms with MSAA 4x and 6.8 ms without, which says only that the work shrank, not what a Pi 5 will do. Text is cached unhinted (`DISABLE_HINTING`), because hinting snapped stems and baselines to whole pixels and made stairs and uneven stem weights.

Text is glyphon over cosmic-text with Inter (SIL OFL), shipped in `assets/fonts`. Noto Sans subsets cover CJK, Arabic, Hebrew, Thai and Devanagari, about 6.5 MB in the binary, listed after Inter so Latin keeps Inter. CJK has one weight and one regional font for all Han.

Layout is hand written rows, columns and panels from one scale factor, with safe margins for overscan. Focus needs the exact rectangles anyway.

Surface size follows the output mode in kiosk mode (`plan_surface`), so cage does not rescale.

Quality has three steps (High, Medium, Low) that change blur size and passes only. `auto` is the ladder in `glass_bench_render::governor`. Every interval is a multiple of the display refresh interval, read from the HDMI link record or the monitor: a frame is late above 1.4 intervals, 20 late frames step down, the first 120 intervals after start are ignored, a screen change, a details open, playback start or a resize holds the ladder for 30 intervals, and 3600 intervals (a minute at 60 Hz) of frames that were not late step it back up. Settings, Quality shows `Auto: High` or `Auto: Medium (stepped down 3 min ago)`, and Settings, System shows the level, the step counts, the frame budget and the HDMI link format. `TVBENCH_QUALITY` forces a start level and `TVBENCH_STATS=1` shows frame times.

Settings, Render scale is Auto, 100 percent, 75 percent or 50 percent. A fixed value is used as is. Auto lowers the scale only after every quality level is spent: 20 late frames at Low set the scale to the current scale times the square root of the frame budget over the mean late frame time, never below 50 percent, and a minute of frames that are not late sets it back to 100 percent. The scene is drawn at that fraction of the window and upsampled, so the picture is softer. The row reads `Auto: 100 percent` until the ladder lowers it. A video layer is always drawn at full scale.

## Golden image

`render/tests/golden` in glass_bench is a committed reference render. The test allows 3 of 255 per channel on at most 0.05 percent of values, which absorbs rasteriser rounding and still fails on a moved edge or a wrong colour. Bless a new one only for an intended visual change.

## Images

Posters and backdrops load on three worker threads: fetch, decode, resize to the card size, then store decoded RGBA in an on disk cache with a 256 MB cap and least recently used eviction. The UI thread uploads at most three textures a frame. Until an image arrives the card shows a seeded gradient, then fades the image in over 0.28 s. A capture taken in the first half second shows the fade part way, so captures wait for the load and 24 frames.

## Focus and input

Everything goes through one winit free layer. `window.rs` converts winit events into `glass_bench_core::input::Event` and hands them to `App::input`. `Input` translates them into `Command` values: remote keys, hover, click with a count, drag, long select, scroll, tab, jumps, type ahead, text edits, clipboard, fullscreen, quit, search.

The latest device wins, so pointer hover and keyboard focus never fight. The pointer hides after 3 seconds, never in kiosk mode and never over playback. Pointer and touch focus is a lighter pill (the rest fill lifted to `pointer_rest_cap` in the glass_bench_ui theme) with a ring on cards and buttons, remote and keyboard focus keeps the full pill and the lifted glow. A key press, a wheel or the pointer leaving the window drops the hover look at once.

Hit testing reuses the painted layout. Each view records a glass_bench `router::Hits` list while it paints. Every page view implements the glass_bench `router::Surface` itself and `page::PageSurface` for the app side (outcomes, scroll bar); `app/surfaces.rs` only picks the top layer. `Nav` in `glass_bench_core::focus` holds Tab, Home, End and pages.

Text goes through `glass_bench_core::text_field::TextField`: grapheme aware caret and selection, word jumps, clipboard edits, a masked mode and IME preedit. Search and every setup field use it, and the on screen keyboard edits the same field.

## Screens and shared parts

Each screen is a module directory `crates/tv-app/src/view_*/` whose files each hold one job (state, painting, keys, pointer, data); no view file passes 600 lines. Screens compose shared parts and never copy them: glass_bench for focus, input, text field geometry, `ListMetrics`, `ScrollState`, `ToastStack`, cards, messages and skeletons; `ui.rs`, `panel.rs`, `text_widget.rs`, `settings_rows.rs` and `page.rs` in tvbench for the app look. [ui-guide.md](ui-guide.md) is the module map and the rule book, and `scripts/check-ui-rules.sh` enforces the rules in CI.

Device input reads `/proc/bus/input/devices` every 3 seconds and opens keyboards, remotes, IR and CEC input devices (`tv_core::remote`, `tv_app::device_input`). A press seen from both the window and a device within 50 ms counts once.

## Setup, screensaver, contrast

First boot setup is a set of screens inside the launcher. The state machine in `tv_core::setup` covers only the network step (cable, wifi list, wifi password) and then wraps a `tv_core::sources::Editor`, the same flow Settings uses to add a source, so there is one implementation. Every slow step is an `Action` with an id, a `Runner` executes it on a thread, and a reply from an earlier generation of the editor or an id that is no longer pending is dropped. The source step shows a grid: servers found on the LAN first (each from a connector's `discover`, run in parallel per kind and merged as results arrive), then one card per backend compiled in, then a Skip card on first boot. A found server skips the address step and goes straight to its sign in style from the spec (Quick Connect, user and password, or the form). After a save the machine offers Add another source or Finish. Skip records only the setup done flag in `config.db` so setup does not return, and Home shows its empty state.

`glass_bench_core::idle::IdleClock` counts idle time from a delta, so tests use a fake clock. A key press ends the screensaver and is not passed on, and playback keeps the box awake. High contrast switches text to near full strength, panels to solid dark and the focus ring to a thick white ring.

## Display link

The HDMI link format matters because a 4:2:2 link fringes white text. `tvbench-hdmi-link.service` reads the DRM state after the first frame and writes the HDMI mode, bit depth and colour format to `/run/tvbench/hdmi-state`. Settings shows a Display link row when that file exists, with a hint when the format is subsampled. The parser is `crates/tv-app/src/hdmi_link.rs`.
