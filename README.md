# tvbench

An ad-free, flashable media centre OS for TV boxes, with a modern home screen and Jellyfin as the backend.

## Vision

1. Flash an image to a Raspberry Pi 5 and it boots straight into the home screen. No ads, no accounts.
2. A Google TV style home screen and remote navigation without Google, smooth on a Pi, not laggy like LibreELEC.
3. Jellyfin as the media backend. Other sources you own come later behind one source trait.
4. Updates and recovery that cannot brick the box: A/B slots and a way back from a bad update.

Not goals: torrent, debrid or pirated sources, ads, trackers or telemetry, any requirement for a Google account or Google services.

## Chosen platform

A Linux kiosk image: Buildroot, the Raspberry Pi kernel, the cage Wayland kiosk compositor, a Rust launcher and lumina-video with GStreamer for playback. Updates use RAUC with two root slots and the Pi firmware tryboot flag. The reasons and the sources are in `docs/analysis.md`. The slice plan is in `docs/plan.md`.

The launcher is written in Rust on wgpu and winit (see `docs/architecture.md`). The image build and flashing scripts below are still planned and do not work yet.

## Launcher layout

- `crates/tv-core`: media model, provider traits, focus engine. No GPU code.
- `crates/tv-render`: the wgpu 2D renderer. Windowed and offscreen share one code path.
- `crates/tv-app`: the `tvbench` binary.
- `crates/tv-providers`: Jellyfin, LocalFolder and the out of process provider adapter.
- `docs/architecture.md`: stack choices and reasons.

## Build and test the launcher

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Tests that draw use software Vulkan (lavapipe), so no GPU is needed:

```
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json
```

## Build and flash (planned)

```bash
scripts/build-image.sh pi5
scripts/flash.sh --image out/tvbench-pi5.img --device /dev/sdX
```

The bootable USB maker will also be offered inside the bench-suite launcher, built on the same flashing crate.

## Licence

MIT, see `LICENSE`. The image bundles GPL components (libcec, the Linux kernel), so a shipped image is distributed under their terms with sources offered.
