# Architecture

## Crates

- `tv-core`: media model, provider traits, registry, focus engine. Pure logic, no GPU, so it is unit tested anywhere.
- `tv-render`: the wgpu renderer. One code path draws to a scene texture; the window blits it to the surface and the offscreen path reads it back to a PNG.
- `tv-app`: winit event loop, screens, input mapping, the `tvbench` binary.

## Stack decisions

### Window and GPU: winit 0.30 and wgpu 30

winit gives one event loop on Wayland (the kiosk case), X11, macOS and Windows. wgpu runs on Vulkan (Mesa V3DV on the Pi 5), Metal and DX12, so there is no GPU specific code. The window path renders the scene into an `Rgba8Unorm` texture and blits it to the surface with the sRGB suffix removed, so window output and PNG output match byte for byte in colour handling.

### 2D drawing: own instanced renderer

vello was rejected: it needs compute shaders and a large storage buffer budget, which a Pi 5 class Vulkan driver handles poorly, and a launcher draws a few hundred rounded rectangles and images, not arbitrary vector paths. The renderer is one pipeline with one instance per primitive. The fragment shader computes a signed distance field for the rounded rectangle, which gives crisp anti aliased edges, rings, soft shadows and glows (a logistic approximation of a gaussian falloff from the same distance), gradients, radial gradients, textured quads with rounded corners and a moving shine band. Consecutive quads with the same texture become one draw call. Clip rectangles and alpha are stacked on the CPU and baked into each instance.

### Blur and frosted glass

`snapshot_backdrop` ends the current pass and builds a blurred copy of everything drawn so far: scene to half size, quarter size, then an eighth size (sixteenth on low quality), then separable 9 tap gaussian passes at that size, twice on high quality. `blurred_backdrop` then draws that texture clipped to a rounded rectangle, which is the frosted glass used by bars and panels. Blurring at a reduced size makes the cost nearly independent of the output resolution.

### Text: glyphon over cosmic-text, Inter

glyphon was adopted: it is a glyph atlas renderer on wgpu on top of cosmic-text, which gives shaping with rustybuzz (kerning, ligatures), font fallback, subpixel glyph placement through swash and ellipsis. A cache keyed by text, size, weight and width avoids reshaping every frame. The font is Inter (Regular, Medium and Bold), licensed under the SIL Open Font Licence 1.1, shipped in `assets/fonts` with its licence. ### Fallback fonts for other scripts

Inter has no CJK, Arabic, Hebrew, Thai or Devanagari glyphs, so those titles drew as boxes. The font database now also holds Noto Sans fonts under the SIL OFL (`assets/fonts/Noto-LICENSE.txt`). The database lists Inter first, so Latin, Greek and Cyrillic still use Inter (`latin_still_uses_inter`) and cosmic-text only falls back for characters Inter lacks. Sizes embedded in the binary:

| Font | Size |
|---|---|
| Noto Sans CJK subset (kana, Hangul, about 12600 common Han, punctuation, Regular only) | 5.4 MB |
| Noto Sans Arabic Regular and Bold | 0.50 MB |
| Noto Sans Devanagari Regular and Bold | 0.49 MB |
| Noto Sans Thai Regular and Bold | 0.08 MB |
| Noto Sans Hebrew Regular and Bold | 0.05 MB |
| Total | about 6.5 MB |

The full Noto Sans CJK file is 19.5 MB per weight. The subset was made with fontTools from the common Han sets of GB2312, Big5, Shift JIS and KS X 1001, so rare characters fall back to a box. One regional font (JP) is used for all Han, so Chinese and Korean Hanja use Japanese forms. CJK has only a Regular weight, so bold titles in those scripts are not bold. The cost is binary size and a slightly slower start (about 6.5 MB more fonts to parse); on a Pi 5 image it is under 1 percent of the root file system. `every_supported_script_shapes_to_real_glyphs` checks Japanese, Chinese, Korean, Arabic, Hebrew, Thai and Devanagari shape to glyph ids other than 0.

### Layout

Hand written row and column layout in the app, not taffy: the screens are a fixed set of rails, rows and panels with sizes derived from one scale factor, and focus needs the exact rectangles anyway.

### Golden image tolerance

The same scene rendered twice, and on two separate renderer instances, on lavapipe (llvmpipe, LLVM 19.1.7) differs by 0 in every channel. Only one lavapipe version is installed here, so a cross version spread could not be measured. The golden test therefore allows 3 of 255 per channel on at most 0.05 percent of values: that absorbs one step of rounding differences between rasteriser versions while still failing on any real change such as a moved edge or a wrong colour.

## Images

Posters and backdrops load on three worker threads: fetch (a `Fetcher`, generated art for Demo and LocalFolder, HTTP for Jellyfin), decode with the `image` crate, resize to the card size (240x360 posters, 384x216 stills, 512x288 backdrops), then store the decoded RGBA in an on disk cache keyed by source and size. The cache has a size cap (256 MB) and evicts the least recently used file first. The UI thread only polls finished images and uploads at most three textures a frame, so a slow server cannot stall a frame. Until an image arrives the card shows a seeded gradient with a shimmer, then the image fades in over 0.28 s. `tests/flat_frames.rs` runs the real app against a fetcher that sleeps 400 ms per image and asserts the median frame time stays within noise and no frame waits for a fetch. A warm cache run needs no fetch at all.

## Providers in practice

The `tv-providers` crate holds Jellyfin and LocalFolder. The app reaches them only through `register_all` and the registry, so adding LocalFolder changed no file in `tv-render`, the focus engine or the screens (`git show --stat` for that commit lists two files, both under `crates/tv-providers`). Both pass `tv-core::provider_tests`. Jellyfin was tested against a real Jellyfin 12.4 container with a library generated by ffmpeg (`testsrc`, `smptebars` and sine tones, no copyrighted media). The suite found one real quirk: Jellyfin answers an unknown id with its root folder, which the provider now maps to not found. Jellyfin 12 rejects the old `X-Emby-Authorization` header, so the client sends `Authorization: MediaBrowser ...`. Progress is written with the user data endpoint so that a stopped position lands in Continue watching. Tokens are stored by reference in `credentials.json`, created with mode 0600, never in `providers.toml`.

## Playback

libmpv development files are not installed on this machine, and the mpv render API into a wgpu texture is not available through them here, so playback runs mpv as a separate process controlled over its JSON IPC socket. The launcher starts mpv fullscreen with its own input config, observes `time-pos`, `duration`, `pause` and `track-list`, and shows a now playing overlay underneath. Select pauses, left and right seek 10 seconds, back stops mpv and returns. Position is reported to the provider every 10 seconds and on exit, and a position past 92 percent or the end of the file marks the item watched. On a real Pi 5 `--hwdec=auto-safe` is set and hardware decode, 4K playback and the kiosk window handover are for the hardware step.

## Threads and the UI

No provider call runs on the UI thread. `jobs::Job` runs a closure on a worker thread with a `Ctx` that carries a request id, a timeout and a cancel token, and polls for the result each frame. Dropping a job cancels it. `Data` hands out jobs for the Home rows, details, search, library, health and play requests, and a single ordered `Reporter` thread sends progress, watched and favourite writes so they reach the server in the order they happened. `HomeLoader` shows a skeleton immediately, then fills each row as its own job finishes. mpv is started without blocking: `MpvIpc::start` spawns the process and `poll` connects to its socket once it appears, with a 10 second limit. `tests/app.rs` runs the real app against a provider that sleeps 300 to 600 ms per call and asserts that no `App::step` takes longer than 50 ms and that opening details returns at once.

## Screensaver, high contrast and the clock

`tv_core::idle::IdleClock` counts idle time from a delta, so tests drive it with a fake clock. Any key press ends the screensaver and is not passed on, playback keeps the box awake, and the delay is a setting (never, 1, 5, 15 or 30 minutes). The corner clock reads `App::wall_clock`, a closure tests replace. High contrast switches text to near full strength, panels to solid dark with a light border, and the focus ring to a thick white ring; `tests/high_contrast.rs` measures a 7:1 contrast ratio for the settings hint text.

## Backdrop fade in captures

A still taken in the first half second after a screen opens shows the backdrop texture part way through its 0.28 s fade, so it looks darker and flatter. That, not the quality level, made an earlier high quality Home still look darker than the low one. Captures wait for the load and for 24 frames. `tests/quality_parity.rs` checks that high and low render the same brightness once settled.

## First boot setup

Setup is a set of screens inside the launcher, not a second program. The state machine lives in `tv_core::setup` (no GPU, unit tested): every slow step is an `Action` with an id, a `Runner` executes it on a thread against the `Network` and `ServerApi` traits, and a reply whose id is no longer pending is ignored, which is how late answers after Back are dropped. `view_setup.rs` paints it with the same Inter text, glass panels, focus spring and screen tween as the other views, and `osk.rs` is the key painter shared with search. Discovery and Quick Connect are in `tv-providers` (`discovery.rs`, `jellyfin_setup.rs`). On success `setup::store` writes the Jellyfin entry to `providers.toml` and the token to the credentials file, and the app reloads its registry and opens Home. Later boots find the entry and skip setup. Privacy is in `docs/privacy.md`.

## Input

The remote, a mouse, a keyboard and touch all go through one winit free layer. `window.rs` only converts winit events into `tv_core::input::Event` (pointer moved, button, wheel, key with modifiers, text, IME, touch) and hands them to `App::input`. `tv_core::input::Input` translates them into `Command` values: remote keys, hover, press, click with a click count, drag, long select, scroll, tab, jumps, type ahead, text field edits, copy, cut, paste, fullscreen, quit and open search. It also owns the last device rule (the latest device wins, so the pointer hover and the keyboard focus never fight), the pointer hide timer (3 seconds, never in kiosk mode, never over playback) and touch inertia.

Hit testing reuses the painted layout. Each view records a `pointer::Hits` list while it paints (card, button, tab and key rectangles, already clipped to their row), so there is no second layout. `Pointable` is the small trait every view implements: focus at a slot, navigate (Tab, Home, End, pages), scroll, type ahead and an optional text field. `App` in `app/pointer_input.rs` maps window pixels to the design canvas (scale and safe area) and calls the active view, the top details view first.

Text goes through `tv_core::text_field::TextField`: grapheme aware caret and selection, word jumps, Backspace and Delete, clipboard edits, a masked mode for passwords, and IME preedit shown underlined at the caret. The search box and every setup field use it, so any Unicode text is accepted. The on screen keyboard edits the same field. The clipboard is `arboard` with the Wayland data control feature, with an in memory fallback.

Pointer and touch focus is drawn as a bright ring and the keyboard and remote focus keeps the lifted glow, so the two are never confused. A thin scroll indicator appears for a moment after scrolling, and a key hints bar appears after keyboard use (Settings, Key hints turns it off).

## Not Pi numbers

All frame times quoted from this repository come from software rendering on a desktop CPU and say nothing about a Pi 5.
