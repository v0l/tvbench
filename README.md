# tvbench

An ad-free, flashable media centre OS for TV boxes, with a modern home screen and Jellyfin as the backend.

## Vision

1. Flash an image to a Raspberry Pi 5 and it boots straight into the home screen. No ads, no accounts.
2. A Google TV style home screen and remote navigation without Google, smooth on a Pi, not laggy like LibreELEC.
3. Jellyfin as the media backend. Other sources you own come later behind one source trait.
4. Updates and recovery that cannot brick the box: A/B slots and a way back from a bad update.

Not goals: torrent, debrid or pirated sources, ads, trackers or telemetry, any requirement for a Google account or Google services.

## Chosen platform

A Linux kiosk image: Buildroot, the Raspberry Pi kernel, the cage Wayland kiosk compositor, a Rust launcher (egui, with Slint as the fallback) and libmpv for playback. Updates use RAUC with two root slots and the Pi firmware tryboot flag. The reasons and the sources are in `docs/analysis.md`. The slice plan is in `docs/plan.md`.

Status: planning only. There is no product code yet, so the commands below are the planned interface and do not work until slices 1 and 2 land.

## Build and flash (planned)

```bash
scripts/build-image.sh pi5
scripts/flash.sh --image out/tvbench-pi5.img --device /dev/sdX
```

The bootable USB maker will also be offered inside the bench-suite launcher, built on the same flashing crate.

## Licence

MIT, see `LICENSE`. The image bundles GPL components (libmpv, libcec, the Linux kernel), so a shipped image is distributed under their terms with sources offered.
