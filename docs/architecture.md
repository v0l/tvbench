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

glyphon was adopted: it is a glyph atlas renderer on wgpu on top of cosmic-text, which gives shaping with rustybuzz (kerning, ligatures), font fallback, subpixel glyph placement through swash and ellipsis. A cache keyed by text, size, weight and width avoids reshaping every frame. The font is Inter (Regular, Medium and Bold), licensed under the SIL Open Font Licence 1.1, shipped in `assets/fonts` with its licence. System fonts are not loaded, so output is the same on every machine, which the golden tests rely on.

### Layout

Hand written row and column layout in the app, not taffy: the screens are a fixed set of rails, rows and panels with sizes derived from one scale factor, and focus needs the exact rectangles anyway.

### Golden image tolerance

The same scene rendered twice, and on two separate renderer instances, on lavapipe (llvmpipe, LLVM 19.1.7) differs by 0 in every channel. Only one lavapipe version is installed here, so a cross version spread could not be measured. The golden test therefore allows 3 of 255 per channel on at most 0.05 percent of values: that absorbs one step of rounding differences between rasteriser versions while still failing on any real change such as a moved edge or a wrong colour.

## Not Pi numbers

All frame times quoted from this repository come from software rendering on a desktop CPU and say nothing about a Pi 5.
