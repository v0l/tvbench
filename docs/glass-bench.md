# glass_bench

`glass_bench` is the UI system of tvbench as a reusable family of crates: an instanced wgpu renderer, springs and tweens, a directional focus grid, pointer and key routing, and glass style components, all driven by a `Theme`. It lives in its own public repository, https://github.com/v0l/glass_bench, and tvbench depends on it by git rev. It is not published to crates.io.

## Crates and dependency direction

```
glass_bench_fonts            Inter and Noto bytes, nothing else
glass_bench_core             geometry, motion, focus, input, text field, Scale
glass_bench_render  -> core  renderer, painter, text, quality ladder, governor, kit, hdr
glass_bench_ui      -> core, render   theme, components, focus animation, layout helpers
glass_bench         -> all   facade that re-exports
```

Nothing in those crates names `tv_core`, `tv_providers`, `MediaItem`, `Jellyfin` or `tvbench`; the glass_bench repository tests that. tvbench has no copy: `crates/tv-app/tests/no_glass_copy.rs` fails on a `glass/` directory, a path dependency on one, or a glass package that does not come from the git source. tvbench names `glass_bench_core::{geom, focus, motion, input, idle, text_field}` where it uses them; no tvbench crate re-exports a dependency we own (`crates/tv-app/tests/player_boundary.rs`).

| Crate | Holds | Dependencies and licences |
|---|---|---|
| `glass_bench_core` | `Color`, `Rect`, `Transfer`, `Scale`, `Spring`, `Ease`, `Crossfade`, `FocusGrid` with column memory and `Align`, `Input`, `TextField`, `IdleClock` | `unicode-segmentation` (MIT or Apache-2.0), `serde` optional |
| `glass_bench_fonts` | Inter (SIL OFL) and the Noto subsets (SIL OFL), about 7.6 MB | none |
| `glass_bench_render` | `Gpu`, `Renderer`, `Painter`, `FontSet`, `TextEngine`, `Quality`, `governor::Ladder`, mips, analytic edge coverage, `tonemap`, optional `dovi`, `kit` helpers | `wgpu` 30 (MIT or Apache-2.0), `glyphon` 0.12 (MIT or Apache-2.0 or Zlib), `bytemuck` (Zlib or Apache-2.0 or MIT), `pollster`, `anyhow`, `log` (MIT or Apache-2.0), `png` and `dolby_vision` (MIT) optional |
| `glass_bench_ui` | `Theme`, `Skin`, `FocusAnim`, glass panel, pill focus, tabs, button, pill, card, corner pills, hero text, message, skeleton, toast, rail and list rects | core, render |
| `glass_bench` | re-exports, features | all of the above |

## Features

| Feature | Default | Effect |
|---|---|---|
| `bundled-fonts` | off | `FontSet::bundled()` and the default font set of `Renderer::new` carry Inter and the Noto fallbacks (about 6.5 MB). Without it the caller passes fonts with `Renderer::with_fonts` |
| `dolby_vision` | off | `dovi`: RPU parsing with the `dolby_vision` crate (MIT) |
| `kit` | off | `aa`, `frames`, `image_out`, `showcase`: deterministic frame sequences, layout box checks, stills as PNG (`png`, MIT or Apache-2.0), the aa measurement scene |

`tonemap` (CPU and GPU tone mapping, the HDR composer, the `VideoLayer` output path) is always built because the renderer's video path uses it. `dovi` is the only part of the HDR work behind a feature, so `dolby_vision` stays off by default.
| `serde` | off | serde derives on `Transfer` |

No `image` crate, no network and no provider is in any crate. Images reach the renderer as RGBA bytes through `Renderer::create_texture`, and apps load them through their own code.

## What stays in tvbench

The tvbench card art (`MediaItem` to `CardArt`), `tag_for`, badge rows, the wall clock, the audio note, `Backdrop` (it loads through tvbench textures), the `Layout` margins and the screens. `crates/tv-app/src/ui.rs` keeps the old function names as thin wrappers that build a `Skin` from `Theme::cinema()` plus tvbench's high contrast and pointer settings, and call the glass components. No global state lives in glass_bench: high contrast, pointer mode and reduced motion are fields of `Theme` and `Skin`.

## Theme

```rust
pub struct Theme {
    pub name: &'static str,
    pub paper: Color,
    pub ink: Color,
    pub accent: Color,
    pub glass: GlassTokens,
    pub focus: FocusTokens,
    pub radii: Radii,
    pub type_scale: TypeScale,
    pub spacing: Spacing,
    pub motion: MotionPreset,
    pub high_contrast: bool,
}
```

`GlassTokens` holds the dark tint, the ring alpha and width, the blur strength and the high contrast values. `FocusTokens` holds the glow, the focus fill, the ring widths for pointer mode and high contrast, and the scale gains. `Radii` holds panel, card and skeleton. `TypeScale` holds sizes and weights. `Spacing` holds the tab, button and pill measures. `MotionPreset` holds the focus spring, the shine time and the focus move time, and `Theme::with_reduced_motion(true)` makes every `FocusAnim` spring a snap. `CardTokens` and `HeroTokens` hold every card and hero measure. `Theme::cinema()` reproduces tvbench. `Theme::daylight()` is a light theme. `theme.with_high_contrast(true)` gives the high contrast variant.

## Quality, Scale, Skin

`Quality` has three levels and `Quality::profile()` returns a `QualityProfile` per level: blur on, blur divisor and passes, shadow, glow, MSAA samples, anisotropy and mips. `governor::Ladder` is the auto ladder: every interval is a multiple of the display refresh interval, set with `set_refresh_hz`, and it has no other thresholds. `Scale::fit(window_w, window_h, design_h, min_w)` turns dp into pixels for 720p, 1080p, 4K, ultrawide, portrait and tablet. `Skin` is a `Theme` plus the pointer mode flag and is the first argument of every component.

## Tests

Tests live with their code in the glass_bench repository: the focus, motion, input and text field tests in core, the aa, mips, cover, golden and text tests in render, the governor tests, and in tvbench the stress layout and flat frame tests keep running through the wrappers. New tests render every component in both themes at the eight sizes of [testing.md](testing.md) and fail on overlapping text boxes or panels. The still check is `layoutshots` before and after each move with the PNGs compared byte for byte.

## Examples

`examples/gallery.rs` in glass_bench renders every component in both themes to PNG headless, and with `--window` opens a winit window. `hello.rs` is a window with a rail of cards, focus and motion in under 150 lines. Neither is run by tests on a real display.

## Where it lives and how a fix lands

The workspace `Cargo.toml` has one `[workspace.dependencies]` entry per crate (`glass_bench_core`, `glass_bench_render`, `glass_bench_ui`), each pinned to the same `rev`. `tv-core` and `tv-app` use them with `workspace = true` and the features listed above. `Cargo.lock` records the resolved commit.

A fix lands in the glass_bench repository first, with its tests. Then bump the rev here:

```
scripts/bump-pins.sh
```

It bumps glass_bench, lumina-video and hwmedia to their remote heads in chain order (hwmedia first, then lumina-video, then glass_bench), re-resolves with `cargo metadata` and prints the pin diff. `scripts/check-pins.sh` is the blocking check that fails when a pin is behind, has two revs for one repo, or carries a branch, path or patch override.

## Local override

Keep a checkout next to tvbench and point cargo at it in `.cargo/config.toml`, which git ignores:

```
[patch."https://github.com/v0l/glass_bench"]
glass_bench_core = { path = "/home/user/git/glass_bench/core" }
glass_bench_render = { path = "/home/user/git/glass_bench/render" }
glass_bench_ui = { path = "/home/user/git/glass_bench/ui" }
glass_bench_fonts = { path = "/home/user/git/glass_bench/fonts" }
```

Remove the file to go back to the pinned rev. Do not commit a change that only works with the override.

## Image build

`cargo vendor --locked` in the Buildroot package hook vendors the git crates (including the 7.6 MB of fonts) next to the crates.io ones and prints a `[source."git+https://github.com/v0l/glass_bench?rev=..."]` section with `replace-with = "vendored-sources"`. The hook writes that output to `.cargo/config.toml`, so the git source needs no extra step.
