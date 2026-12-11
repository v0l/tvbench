# Build

One entry point builds every target: `scripts/build <target> [--release]`. This page is the design and the target matrix. The sections marked "design" are not implemented yet; the table of today's scripts is what exists now.

## What exists today

| Target | Script | Needs on the host | Output |
|---|---|---|---|
| linux deb (arm64) | `scripts/build-deb.sh` | an arm64 host, or prebuilt arm64 binaries in `TVBENCH_BIN_DIR`; `dpkg-deb` | `out/deb/tvbench_*.deb`, `tvbench-os_*.deb` |
| Pi 5 image (Debian) | `scripts/build-debian-image.sh` | arm64 machine, root, `systemd-nspawn`, `losetup`, `parted`, `resize2fs` | `out/tvbench-rpios-pi5.img` |
| Pi 5 image (Buildroot) | `scripts/build-image.sh` | any Linux host, builds a toolchain and a kernel | `out/tvbench-pi5.img`, RAUC bundle through `build-bundle.sh` |
| webOS | `scripts/webos-build.sh`, `webos-package.sh`, `webos-release.sh` | `arm-linux-gnueabi-gcc`, `readelf`, `ar`, `jq` | `target/webos/tvbench`, `.ipk`, `webosbrew.json` |
| iOS | `scripts/ios-build.sh sim\|device\|compile` | macOS with Xcode | `target/ios/*.app` |
| macOS, Windows | none | none | none |
| CI | `.github/workflows/ci.yml`, `release.yml` | per job | per job upload, webOS only in `release.yml` |

Problems: every script has its own env names, output directory and checks, the Debian image cannot be made on an x86 desktop, and only webOS has a glibc and size check.

## Host facts checked on the x86 desktop

Present: `aarch64-linux-gnu-gcc`, `arm-linux-gnueabi-gcc`, `clang`, `sccache`, `dpkg-deb`, `fakeroot`, `mcopy` (mtools), `sfdisk`, `mkfs.vfat`, `mke2fs` (in `/usr/sbin`, supports `-d`), `qemu-system-aarch64`, and rust std for aarch64, armv7, x86_64 windows msvc, apple darwin and ios targets.

Missing: `mmdebstrap`, `debootstrap`, `zig`. A host that has to run these needs them installed by the user.

## Decisions (design)

**Entry point.** `scripts/build` is bash glue that runs `cargo run -p xtask --release -- build <target>`. The logic lives in a Rust `xtask` crate, not in bash, because it parses `targets.toml`, writes `build.json`, writes reproducible `ar` and `tar` archives (webOS ipk, deb) without GNU tool flags, and has to run unchanged on macOS and Windows, where bash is not guaranteed. Bash stays for the git, ssh and systemd-run glue only.

**Targets table.** `targets.toml` has one entry per target: `triple`, `features`, `profile`, `linker`, `packager`, `host` (the OS that can build it), `checks` (a list of check names) and a size budget. A new target is a new entry, not a new script.

**Cross compilation.** Per family, the gcc cross packages when the distro ships them (`aarch64-linux-gnu-gcc`, `arm-linux-gnueabi-gcc`, already working for the Pis and webOS), clang with the Apple SDK on the Mac for apple targets, the MSVC toolchain on the Windows box for windows. No zig unless a measurement shows a win, because it is not installed. No emulation anywhere.

**Cache.** One `CARGO_TARGET_DIR` per triple under `/mnt/data/cargo-target/tvbench-<triple>`, shared by every feature set of that triple. `RUSTC_WRAPPER=sccache` when installed. `scripts/build all` runs one cargo at a time and sets `CARGO_BUILD_JOBS` from available memory (one job per 3 GB, at most 3); it never waits on load.

**Output layout.** `dist/<target>/` holds the artifact, `SHA256SUMS` and `build.json` (target, commit, features, rust version, tool versions, size, build seconds, host) and nothing else. The release workflow uploads `dist/<target>/*`; the webOS manifest, the apt repository and the RAUC bundle read from `dist/`.

**Checks.** Every target runs its list from: `size` (budget per target), `no-gpl-ffmpeg` (`check-no-gpl-ffmpeg.sh`), `no-os-code` (`check-os-binary.sh`, non os builds only), `glibc` or deployment target limit, `smoke` (`--version`, only where the host can run the binary), `deb-scripts` (control scripts are trivial).

**Reproducible.** `SOURCE_DATE_EPOCH` is the commit time. Archives are written sorted with fixed owner and mtime. Two builds of one commit must give the same sha256; the test builds the deb and ipk twice and diffs.

**Host that cannot build a target.** Prints one line and exits 3.

## Images without compiling or emulating (design)

Pi images are assembled from signed packages, with no root, no loop device, no mount and no arm64 code run:

1. Root file system: download the official Raspberry Pi OS Lite image once, cached by sha256, and read its partitions with `mcopy` and `debugfs -R "rdump"` (no mount). The alternative, `mmdebstrap --variant=extract` for arm64 from the Debian and Raspberry Pi repositories, avoids the download but needs mmdebstrap, which is not installed here.
2. Our files go in by `dpkg-deb -x` of the tvbench and tvbench-os packages. These ship every unit, enable symlink, `sysusers.d`, `tmpfiles.d`, udev rule and config as a static file, and have no maintainer script that does work. The `deb-scripts` check fails on one. This makes `dpkg-deb -x` equal to `apt install`, so the same package updates a running Pi.
3. Image: `truncate`, `sfdisk` for the partition table, `mke2fs -d <dir>` for the ext4 root (owners through `fakeroot`), `mkfs.vfat` and `mcopy` for the boot partition, `cmdline.txt` PARTUUID set from the sfdisk label id.
4. One recipe with a per board table: rpi4 uses `linux-image-rpi-v8`, rpi5 uses `linux-image-rpi-2712`; firmware, dtb and `config.txt` lines differ and nothing else.
5. `scripts/check-debian-image.sh` becomes a check on files (the extracted root directory), and `scripts/qemu-boot-debian.sh` proves the root boots to the launcher.

The Buildroot path stays for the read only A/B and RAUC design until the Debian image passes the parity list in [debian-os.md](debian-os.md). It is no longer the default.

## Adding a target

1. Add an entry to `targets.toml`.
2. Add a packager in `xtask` if the artifact type is new.
3. List its checks.
4. Add one line to the CI matrix in `.github/workflows/release.yml`.
5. Add a row to the matrix below.

## Matrix

| Target | Triple | Builds on | Packager | Artifact | Cold s | Warm s | Size |
|---|---|---|---|---|---|---|---|
| linux-x86_64 | x86_64-unknown-linux-gnu | linux | deb, tar | deb, tarball | not measured | not measured | not measured |
| linux-aarch64 | aarch64-unknown-linux-gnu | linux | deb | deb | not measured | not measured | not measured |
| rpi4 | aarch64-unknown-linux-gnu | linux | image | img | not measured | not measured | not measured |
| rpi5 | aarch64-unknown-linux-gnu | linux | image | img | not measured | not measured | not measured |
| webos | armv7-unknown-linux-gnueabi | linux | ipk | ipk | not measured | not measured | not measured |
| macos | aarch64-apple-darwin | macos | app, dmg | dmg | not measured | not measured | not measured |
| ios | aarch64-apple-ios | macos | app | app, ipa | not measured | not measured | not measured |
| windows | x86_64-pc-windows-msvc | windows | exe | exe, installer | not measured | not measured | not measured |

The timings are filled in when the entry point exists and the builds have been run on an idle machine. Hardware results go in [status.md](status.md).
