# Build

One entry point builds every target: `scripts/build <target> [--release]`. `scripts/build list` prints the targets, `scripts/build all` builds the ones this host can. A target that needs another host prints one line and exits 3.

```
scripts/build webos
scripts/build linux-aarch64 --release
scripts/build linux-x86_64
```

## How it works

`scripts/build` is bash glue: it builds the `tools/xtask` binary once and runs it inside `systemd-run --user --scope` with a memory cap and `nice 19`. The xtask is a Rust crate rather than bash because it parses `targets.toml`, writes `build.json` and checksums, and has to run unchanged on macOS and Windows. It stays small on purpose: it resolves a target, sets the environment, calls cargo and the existing packagers, and runs the checks.

`targets.toml` has one table per target: `triple`, `host` (the OS that builds it), `packagers`, `elf_machine`, `linker`, `strip`, an optional `sysroot`, `max_mb`, `max_glibc`, `checks`, and one or more `[[target.build]]` entries (cargo arguments and the binaries to take).

Per target the build uses:

| Piece | Choice |
|---|---|
| Target dir | `/mnt/data/cargo-target/tvbench-<triple>` (or `~/.cache/tvbench`), one per triple, shared by every build entry of that triple. `TVBENCH_TARGET_ROOT` overrides the root |
| Compiler cache | `sccache` when installed |
| Jobs | `CARGO_BUILD_JOBS`, else one per 3 GB of available memory, at most 3 |
| Linker | the Debian gcc cross packages (`aarch64-linux-gnu-gcc`, `arm-linux-gnueabi-gcc`); no emulation, no containers |
| C libraries for arm64 | a sysroot unpacked from the Debian arm64 `-dev` packages by `scripts/make-sysroot.sh` (no root, `dpkg-deb -x`), found through `PKG_CONFIG_SYSROOT_DIR`; made once on the first arm64 build |
| Reproducible | `SOURCE_DATE_EPOCH` is the commit time, paths are remapped, archives are sorted with fixed owner and time |

## Output

`dist/<target>/` holds the artifacts, `SHA256SUMS` and `build.json` (target, triple, version, commit with `-dirty` when the tree is, cargo arguments, rust, cargo and linker versions, sccache, source date epoch, artifacts with size and sha256, total size, build seconds, host) and nothing else. `dist/apt` and `dist/bench` are source files that the packagers read, not outputs.

## Checks

Listed per target in `targets.toml`:

| Check | What fails it |
|---|---|
| `elf` | wrong machine, binary over `max_mb`, a needed library not in `libs_file`, a glibc symbol newer than `max_glibc` |
| `no-gpl` | `scripts/check-no-gpl-ffmpeg.sh` |
| `os-binary` | `scripts/check-os-binary.sh`: the plain binary has os strings, or the os binary lacks them |
| `smoke` | `tvbench --version` does not print the workspace version (only where the host can run the binary) |
| `deb-contents` | `scripts/check-deb.sh` on the two debs |

## Measured

Host: the x86_64 desktop, 48 threads, under a constant 50+ load from other work, `CARGO_BUILD_JOBS=3`, `nice 19`, a 12 GB cap, sccache present. Times are wall seconds and CPU seconds (user plus sys), one run each, so no A/A spread is known for the cold numbers. CPU time is the number that does not move with load; wall time here includes the load, so treat wall differences under about 10 percent as noise.

Before, with the scripts that existed:

| Step | Wall | CPU |
|---|---|---|
| `webos-build.sh`, cold target dir | 56 | 173 |
| `webos-build.sh`, one line change | 16 | 161 |
| `build-deb.sh` with prebuilt arm64 binaries | not measured | not measured |
| aarch64 cross build of `tv-app` | not possible: pkg-config and the arm64 FFmpeg headers were missing, `build-deb.sh` refuses to build off an arm64 host | none |

After, with `scripts/build`:

| Target | Cold wall | Cold CPU | One line change wall | One line change CPU | No change wall | Size (artifacts) |
|---|---|---|---|---|---|---|
| webos | 91 (includes building the icon example) | 276 | 16 | 160 | 2.5 | 15 MB ipk |
| linux-aarch64 (two flavours, two debs) | 181 (includes making the sysroot, 16 s) | 587 | 67 | 485 | 25 | 11.2 MB and 11.7 MB debs |
| linux-x86_64 (two flavours, two debs, tarball) | 145 | 550 | 58 | 452 | 29 | 40.8 MB all |

The webOS one line rebuild equals the old script (15.7 against 15.8 s, same CPU). Linux builds two flavours (plain and os) because the os feature changes the binary; they share the triple's target dir, so dependencies compile once per feature set where cargo can share them.

Reproducibility: two builds of the same commit give identical `SHA256SUMS` for webos (ipk), linux-aarch64 (both debs) and linux-x86_64 (both debs and the tarball). What made them differ before: the deb changelog used the current time (now `SOURCE_DATE_EPOCH`), and embedded build paths (now remapped).

## Host facts

x86 desktop: gcc cross compilers for aarch64 and armv7, `clang`, `sccache`, `dpkg-deb`, `fakeroot`, `mcopy`, `sfdisk`, `mkfs.vfat`, `mke2fs -d`, `qemu-system-aarch64`, rust std for aarch64, armv7, x86_64 windows msvc, apple darwin and ios. Missing: `mmdebstrap`, `debootstrap`, `zig`.

Mac (`ssh mac`): macOS 26 on an M1 Pro, Xcode 26.6, rust 1.99, targets aarch64 and x86_64 darwin, aarch64 ios and ios-sim installed, 42 GB free of 926 GB.

Windows box (`ssh win`): Windows 11, rust 1.100, Visual Studio 18 Build Tools with MSVC 14.44 and Windows SDK 10.0.26100, 146 GB free on C.

## Not done yet

These are listed so the matrix does not claim them.

| Target | State |
|---|---|
| rpi4, rpi5 images | design below, not built |
| macos, ios, windows | entries not added; hosts probed above |
| Buildroot (`build-image.sh`, `build-bundle.sh`) | kept for the read only A/B and RAUC design until the Debian image passes the parity list in [debian-os.md](debian-os.md); no longer the default |

## Images without compiling or emulating (design)

Pi images are assembled from signed packages, with no root, no loop device, no mount and no arm64 code run:

1. Root file system: the official Raspberry Pi OS Lite image, downloaded once and cached by sha256, read with `debugfs` (no mount). `mmdebstrap` is not installed here and is not planned.
2. Our files go in by `dpkg-deb -x` of the tvbench-os package, which ships units, enable symlinks, `sysusers.d`, `tmpfiles.d`, udev rules and config as static files and has no maintainer script that does work. A check fails on one.
3. Image: `truncate`, `sfdisk`, `mke2fs -d <dir>` under `fakeroot` for the ext4 root, `mkfs.vfat` and `mcopy` for the boot partition, `cmdline.txt` PARTUUID from the sfdisk label id.
4. One recipe with a per board table: rpi4 uses `linux-image-rpi-v8`, rpi5 uses `linux-image-rpi-2712`; firmware, dtb and `config.txt` differ and nothing else.
5. `scripts/check-debian-image.sh` checks the extracted root, and `scripts/qemu-boot-debian.sh` proves it boots to the launcher.

## Adding a target

1. Add a table to `targets.toml`.
2. Add a packager in `tools/xtask/src/main.rs` if the artifact type is new.
3. List its checks.
4. Add one line to the matrix in `.github/workflows/release.yml`.
5. Add a row to the table above.

Hardware results go in [status.md](status.md).
