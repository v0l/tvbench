# glass_bench

A themeable wgpu UI toolkit for TV and tablet apps: an instanced renderer (rounded rects, rings, glow, shadows, gradients, images with cover crop, text, frosted backdrop blur, shine), springs and tweens, a directional focus grid with column memory, pointer and key routing, and glass components. No egui, no network, no image decoding.

![Cinema theme](docs/gallery-cinema.png)
![Daylight theme](docs/gallery-daylight.png)

```rust
use glass_bench::{Gpu, Painter, Renderer, Skin, Theme};
use glass_bench::ui::button;

let mut r = Renderer::new(std::sync::Arc::new(Gpu::headless()?))?;
let skin = Skin::new(Theme::daylight());
let mut p = Painter::new(1280.0, 720.0);
button(&mut r, &mut p, &skin, "Play", 100.0, 100.0, 0.0, None, true, skin.theme.accent);
r.render(&p)?;
```

## Crates

`glass_bench_core` (geometry, motion, focus, input, text field, scale), `glass_bench_render`, `glass_bench_ui` (theme and components), `glass_bench_fonts` (Inter and Noto), and this facade.

## Features

`bundled-fonts` (Inter and Noto, about 6.5 MB, off by default), `dolby_vision`, `kit` (stills and layout helpers), `serde`.

## Examples

`cargo run --example gallery -- out` renders every component in both themes headless. `cargo run --example gallery -- --window` and `cargo run --example hello` open a window.

## Licence

MIT. Bundled fonts are SIL OFL 1.1.
