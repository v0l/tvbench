# Architecture

## Crates

- `tv-core`: media model, provider traits, registry, focus engine. Pure logic, no GPU, so it is unit tested anywhere.
- `tv-render`: the wgpu renderer. One code path draws to a window surface or to an offscreen texture that is read back to a PNG.
- `tv-app`: winit event loop, screens, input mapping, the `tvbench` binary.

## Stack decisions

Filled in slice by slice below.
