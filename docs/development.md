# Development

## Platform

A Debian (Raspberry Pi OS Lite) image: the Pi kernel, a systemd service that starts the tvbench launcher on the direct display, and lumina-video with FFmpeg and hwmedia for playback. Updates are apt packages. The reasons are in [decisions.md](decisions.md).

## Crates

- `crates/tv-core`: media model, provider traits, focus engine. No GPU code.
- `glass_bench_render` (the glass_bench repository): the wgpu 2D renderer. Windowed and offscreen share one code path.
- `crates/tv-app`: the `tvbench` binary and the screenshot tools (`layoutshots`, `appshots`, `setupshots`, `readmeshots`).
- `crates/tv-providers`: Jellyfin, Emby, LocalFolder, radio, DLNA and the out of process provider adapter.
- `crates/tv-remote`: the phone remote service and its web page.
- `crates/tv-update`: the webOS update logic.
- `crates/tvbench-flash` and `crates/tvbench-usb`: the card writer and its panel.

## Build and test

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
scripts/ci-local --fast
```

The tests run with cargo-nextest. The whole suite stays under 10 minutes. How the tests are run and written is in [testing.md](testing.md).

## Run the demo

```
TVBENCH_SKIP_SETUP=1 TVBENCH_CONFIG_DIR=$(mktemp -d) cargo run --release -p tv-app --bin tvbench
```

`TVBENCH_SKIP_SETUP=1` opens Home with the generated demo library. Without it, a machine with no saved server shows the first boot setup. `TVBENCH_CONFIG_DIR` keeps the demo away from your own saved settings.

## Build the image and flash it

```bash
scripts/build linux-aarch64 --release
TVBENCH_SSH_KEYS=~/.ssh/key.pub scripts/build rpi5 --release
scripts/flash.sh /dev/sdX
```

The writer refuses system disks, NVMe, ZFS, RAID and anything too large, and needs the device name typed again. The image layout is in [debian-os.md](debian-os.md).

## Screenshots

Screenshots are generated, not committed: `appshots`, `setupshots`, `layoutshots` and `readmeshots` write to a directory you name, see [testing.md](testing.md). The pictures in the README are in `docs/media`.

## Writing docs

`scripts/check-docs.sh` runs in CI. Docs describe what is true now, one topic per file, and are linked from [README.md](README.md). Hardware results go in [status.md](status.md) only.

## Licence

MIT, see `LICENSE`. The image bundles GPL components (libcec, the Linux kernel), so a shipped image is distributed under their terms with sources offered.
