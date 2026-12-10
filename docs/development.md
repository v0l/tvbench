# Development

## Platform

A Linux kiosk image: Buildroot, the Raspberry Pi kernel, the cage Wayland kiosk compositor, a Rust launcher, and lumina-video with FFmpeg and hwmedia for playback. Updates use RAUC with two root slots and the Pi firmware tryboot flag. The reasons are in [decisions.md](decisions.md), the code layout in [architecture.md](architecture.md).

## Crates

- `crates/tv-core`: media model, provider traits, focus engine. No GPU code.
- `glass_bench_render` (the glass_bench repository, see [glass-bench.md](glass-bench.md)): the wgpu 2D renderer. Windowed and offscreen share one code path.
- `crates/tv-app`: the `tvbench` binary and the screenshot tools (`layoutshots`, `appshots`, `setupshots`, `readmeshots`).
- `crates/tv-providers`: Jellyfin, Emby, LocalFolder, radio, DLNA and the out of process provider adapter.
- `crates/tv-remote`: the phone remote service and its web page, see [remote.md](remote.md).
- `crates/tv-update`: the A/B update logic, see [updates.md](updates.md).
- `crates/tvbench-flash` and `crates/tvbench-usb`: the card writer and its panel, see [image.md](image.md).

## Build and test

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Tests that draw use software Vulkan (lavapipe), so no GPU is needed:

```
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json
```

The whole suite takes about a minute on a desktop. How the tests are written is in [testing.md](testing.md).

## Run the demo

```
TVBENCH_SKIP_SETUP=1 TVBENCH_CONFIG_DIR=$(mktemp -d) cargo run --release -p tv-app --bin tvbench
```

`TVBENCH_SKIP_SETUP=1` opens Home with the generated demo library. Without it, a machine with no saved server shows the first boot setup. `TVBENCH_CONFIG_DIR` keeps the demo away from your own saved settings.

## Build the image and flash it

```bash
scripts/build-image.sh pi5
scripts/flash.sh /dev/sdX
```

The writer refuses system disks, NVMe, ZFS, RAID and anything too large, and needs the device name typed again. Layout, the qemu build and the manual `dd` route are in [image.md](image.md). The first build takes hours, a rebuild after a launcher change takes minutes.

## Screenshots

Screenshots are generated, not committed. `scripts/shots.sh` writes them to `out/shots`, see [testing.md](testing.md). The pictures in the README are in `docs/media`.

## Writing docs

`scripts/check-docs.sh` runs in CI. Docs describe what is true now, one topic per file, and are linked from [README.md](README.md). Hardware results go in [status.md](status.md) only.

## Licence

MIT, see `LICENSE`. The image bundles GPL components (libcec, the Linux kernel), so a shipped image is distributed under their terms with sources offered.
