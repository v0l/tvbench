# Development

## Platform

A Linux kiosk image: Buildroot, the Raspberry Pi kernel, the cage Wayland kiosk compositor, a Rust launcher, and lumina-video with GStreamer for playback. Updates use RAUC with two root slots and the Pi firmware tryboot flag. The reasons and the sources are in `analysis.md`. The slice plan is in `plan.md`.

The launcher is written in Rust on wgpu and winit, see `architecture.md`.

## Crates

- `crates/tv-core`: media model, provider traits, focus engine. No GPU code.
- `crates/tv-render`: the wgpu 2D renderer. Windowed and offscreen share one code path.
- `crates/tv-app`: the `tvbench` binary and the screenshot tools (`layoutshots`, `appshots`, `setupshots`).
- `crates/tv-providers`: Jellyfin, LocalFolder and the out of process provider adapter.
- `crates/tv-remote`: the phone remote service and its web page, see `remote.md`.
- `crates/tv-update`: the A/B update logic, see `updates.md`.
- `crates/tvbench-flash` and `crates/tvbench-usb`: the card writer and its panel, see `usb-maker.md`.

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

The whole suite takes under a minute on a desktop. How the tests are written is in `testing.md`.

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

`scripts/flash.sh` writes `out/tvbench-pi5.img` (set `TVBENCH_IMAGE` for another file) and with no arguments lists the devices it would accept. The writer refuses system disks, NVMe, ZFS, RAID and anything too large, and needs the device name typed again. The image layout, the qemu build and the manual `dd` route are in `image.md`. The first build takes hours, a rebuild after a launcher change takes minutes.

## Documents

- `image.md`: image contents, size, what was verified under qemu and what was not.
- `pi5.md`: the checks to run on a real Pi 5.
- `updates.md`: slots, signing, rollback, and what is proven without a Pi.
- `boot.md`: boot time work and the stopwatch steps.
- `player.md`, `providers.md`, `apps.md`, `privacy.md`, `remote.md`, `testing.md`.

## Screenshots in the README

The pictures in `media/` come from the demo library with the app's own screenshot tools, headless on lavapipe, at 1920x1080:

```
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
__EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json \
cargo run --release -p tv-app --bin appshots -- out/app 1080
cargo run --release -p tv-app --bin appshots -- out/app transitions
cargo run --release -p tv-app --bin setupshots -- out/setup 1080
cargo run --release -p tv-app --bin layoutshots -- out/layout 1920x1080
cargo run --release -p tv-app --bin readmeshots -- out/readme
```

`readmeshots` makes the player, Details, Search and Quick Connect stills with a short track list and generated art behind the player.

`tour.gif` is every second frame of `seq_row_scroll`, `seq_home_focus` and `seq_open_details` from `appshots transitions`, at 960x540 and 15 fps.

## Licence

MIT, see `LICENSE`. The image bundles GPL components (libcec, the Linux kernel), so a shipped image is distributed under their terms with sources offered.
