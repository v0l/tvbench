# glass_bench

`glass_bench` is the UI system of tvbench as a reusable family of crates: an instanced wgpu renderer, springs and tweens, a directional focus grid, pointer and key routing, and glass style components, all driven by a `Theme`. It lives in `glass/` inside the tvbench workspace and is split into its own repository later, see the end of this file. It is not published.

## Crates and dependency direction

```
glass_bench_fonts            Inter and Noto bytes, nothing else
glass_bench_core             geometry, motion, focus, input, text field, Scale
glass_bench_render  -> core  renderer, painter, text, quality ladder, governor, kit, hdr
glass_bench_ui      -> core, render   theme, components, focus animation, layout helpers
glass_bench         -> all   facade that re-exports
```

Nothing in `glass/` names `tv_core`, `tv_providers`, `MediaItem`, `Jellyfin` or `tvbench`. `glass/core/tests/no_tvbench.rs` fails if a source file does. tvbench depends on the crates by path, and `tv-core` re-exports `glass_bench_core::{geom, focus, motion, input, idle, text_field}` so `tv_core::focus::Key` keeps working.

| Crate | Holds | Dependencies and licences |
|---|---|---|
| `glass_bench_core` | `Color`, `Rect`, `Transfer`, `Scale`, `Spring`, `Ease`, `Tween`, `Crossfade`, `FocusGrid` with column memory and `Align`, `Input`, `TextField`, `IdleClock` | `unicode-segmentation` (MIT or Apache-2.0), `serde` optional |
| `glass_bench_fonts` | Inter (SIL OFL) and the Noto subsets (SIL OFL), about 7.6 MB | none |
| `glass_bench_render` | `Gpu`, `Renderer`, `Painter`, `TextEngine`, `Quality`, `Governor`, mips, analytic edge coverage | `wgpu` 30 (MIT or Apache-2.0), `glyphon` 0.12 (MIT or Apache-2.0 or Zlib), `bytemuck` (Zlib or Apache-2.0 or MIT), `pollster`, `anyhow`, `log` (MIT or Apache-2.0) |
| `glass_bench_ui` | `Theme`, `Skin`, `FocusAnim`, glass panel, pill focus, tabs, button, pill, hero text, message, skeleton, toast, rail and list layout | core, render |
| `glass_bench` | re-exports, features | all of the above |

## Features

| Feature | Default | Effect |
|---|---|---|
| `bundled-fonts` | off | `FontSet::bundled()` and the default font set of `Renderer::new` carry Inter and the Noto fallbacks (about 6.5 MB). Without it the caller passes fonts with `Renderer::with_fonts` |
| `hdr` | off | `tonemap`: CPU and GPU tone mapping, the HDR composer, `VideoLayer` output path |
| `dolby_vision` | off | `dovi`: RPU parsing with the `dolby_vision` crate (MIT), implies `hdr` |
| `kit` | off | `kit`: deterministic frame sequences, layout box checks, stills as PNG (`png`, MIT or Apache-2.0), the aa measurement scene |
| `serde` | off | serde derives on `Transfer` |

No `image` crate, no network and no provider is in any crate. Images reach the renderer as RGBA bytes through `Renderer::create_texture`, and apps load them through their own code. A caller trait for that is `glass_bench_ui::TextureSource`.

## What stays in tvbench

The card for a `MediaItem`, `tag_for`, corner pills and badge rows, the wall clock, the audio note, `Backdrop` (it loads through tvbench textures), the `Layout` margins and the screens. `crates/tv-app/src/ui.rs` keeps the old function names as thin wrappers that pass `Theme::cinema()` and the global high contrast and pointer flags to the glass components.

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

`GlassTokens` holds the dark tint, the paper tint, the ring alpha and width, the blur strength and the high contrast fill. `FocusTokens` holds the glow blur and alpha, the focus fill, the ring widths for pointer mode and high contrast, and the scale gain. `Radii` holds panel, card, chip and the pill ratio. `TypeScale` holds sizes and weights for tab, button, title, meta, body, hint and chip. `Spacing` holds the pill height, the tab padding and gap, and the button height. `MotionPreset` holds the focus and lift springs, the shine time and the focus move time. `Theme::cinema()` reproduces tvbench exactly. `Theme::daylight()` is a light theme with dark ink. `theme.high_contrast()` returns the high contrast variant.

## Quality, Scale, Skin

`Quality` has three levels, and `Quality::effects()` says per level which effects are on and how big the blur is. `Governor` is the auto ladder: every interval is a multiple of the display refresh interval, set with `set_refresh_hz`, and it has no other thresholds. `Scale::fit(window_w, window_h, design_h, min_w)` turns dp into pixels for 720p, 1080p, 4K, ultrawide, portrait and tablet. `Skin` is a `Theme` plus the pointer mode flag and is the first argument of every component.

## Tests

Tests move with their code: the focus, motion, input and text field tests in core, the aa, mips, cover, golden and text tests in render, the governor tests, and in tvbench the stress layout and flat frame tests keep running through the wrappers. New tests render every component in both themes at the eight sizes of [testing.md](testing.md) and fail on overlapping text boxes or panels. The still check is `layoutshots` before and after each move with the PNGs compared byte for byte.

## Examples

`glass/glass_bench/examples/gallery.rs` renders every component in both themes to PNG headless, and with `--window` opens a winit window. `hello.rs` is a window with a rail of cards, focus and motion in under 150 lines. Neither is run by tests on a real display.

## Splitting into its own repository

Run these only after the user has added the project. They copy `glass/` with its history and leave tvbench history alone.

```
git clone --no-local /path/to/tvbench glass_bench_split
cd glass_bench_split
git subtree split --prefix=glass -b glass-only
cd ../glass_bench
git pull ../glass_bench_split glass-only
```

Then in the new repo add a workspace `Cargo.toml` listing the five crates, run `cargo test --workspace` and `cargo publish --dry-run` in dependency order (fonts, core, render, ui, facade). In tvbench replace the path dependencies with the git or registry version and delete `glass/`.
