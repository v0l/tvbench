# Build

One entry point builds every target: `scripts/build <target> [--release]`. `scripts/build list` prints the targets, `scripts/build all` builds the ones this host can. A target that needs another host prints one line and exits 3.

```
scripts/build webos
scripts/build linux-aarch64 --release
scripts/build linux-x86_64
TVBENCH_SSH_KEYS=~/.ssh/key.pub scripts/build rpi5
```

## How it works

`scripts/build` is bash glue: it builds the `tools/xtask` binary once and runs it inside `systemd-run --user --scope` with a memory cap and `nice 19`. The xtask is a Rust crate rather than bash because it parses `targets.toml`, writes `build.json` and checksums, and has to run unchanged on macOS and Windows. It stays small on purpose: it resolves a target, sets the environment, calls cargo and the existing packagers, and runs the checks.

`targets.toml` has one table per target: `triple`, `host` (the OS that builds it), `packagers`, `elf_machine`, `linker`, `strip`, an optional `sysroot`, `max_mb`, `max_glibc`, `checks`, and one or more `[[target.build]]` entries (cargo arguments and the binaries to take). An image target has `board`, `needs` (the target whose debs it uses) and no build entries.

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

| Check | What fails it |
|---|---|
| `elf` | wrong machine, binary over `max_mb`, a needed library not in `libs_file`, a glibc symbol newer than `max_glibc` |
| `no-gpl` | `scripts/check-no-gpl-ffmpeg.sh` |
| `os-binary` | `scripts/check-os-binary.sh`: the plain binary has os strings, or the os binary lacks them |
| `smoke` | `tvbench --version` does not print the workspace version (only where the host can run the binary) |
| `deb-contents` | `scripts/check-deb.sh`: file lists, conflicts, and no maintainer script beyond the two line sysusers and tmpfiles `postinst` |
| `rpi-image` | `scripts/check-rpi-image.sh` on the finished image file, no mount |

## Packages are static

`tvbench` and `tvbench-os` ship everything as files so that `dpkg-deb -x` into a root gives what `apt install` gives: the units, their `multi-user.target.wants` symlinks in `/etc/systemd/system`, `sysusers.d`, `tmpfiles.d`, the udev rule, sysctl and journald drop ins, the apt config. The only maintainer script is a `postinst` that runs `systemd-sysusers tvbench.conf` and `systemd-tmpfiles --create tvbench.conf`; `check-deb.sh` fails on a `preinst`, `prerm`, `postrm`, `triggers` or any other line. The image builder runs the same two commands with `--root`, so no arm64 code runs.

What the old packages did and where it lives now:

| Old maintainer script work | Now |
|---|---|
| `adduser --system tvbench`, home `/var/lib/tvbench` | `sysusers.d/tvbench.conf` line `u` |
| `adduser tvbench video audio render input` | `sysusers.d` `m` lines |
| `install -d` of the state directories with owner and mode | `tmpfiles.d/tvbench.conf` |
| `deb-systemd-helper enable` of ten units and the apt helper path | symlinks in `/etc/systemd/system/multi-user.target.wants` inside the package |
| `systemctl daemon-reload`, `udevadm control --reload` | dpkg triggers of systemd and udev do this on a running box |
| stop on `prerm`, `deluser` on purge | dropped: removing the package leaves the user and the data, as a media centre should |

Not in the packages and set by the image builder: hostname, root `authorized_keys`, `sshd_config.d` (key only login), disabling `userconfig`, `sshswitch` and `avahi`, masking `getty@tty1`, `cloud-init.disabled`, the empty `/etc/machine-id` that makes `tvbench-first-boot` generate host keys, the empty apt source, `20auto-upgrades`, the boot partition files, `config.txt` lines per board and the `cmdline.txt` PARTUUID. The root grow on first boot is `tvbench-grow-root.service`, and the stock `resize` word is removed from `cmdline.txt`.

## Images without compiling or emulating

`scripts/build rpi5` and `scripts/build rpi4` assemble an image from the Raspberry Pi OS Lite image (downloaded once, cached by sha256) and the apt repositories, with no root, loop device, mount, nspawn or arm64 code:

1. Read the two partitions of the Lite image with `dd`, the root with `debugfs rdump` inside one `fakeroot` session, the boot partition with `mcopy`.
2. `apt-get install -d` against a private apt state, with the Lite image's own dpkg status as the installed set, downloads only what tvbench-os needs that Lite lacks (about 100 packages, 107 MB), signed by the Debian and Raspberry Pi keyrings.
3. `dpkg --unpack --force-script-chrootless` unpacks them into the root, then the status file is marked installed. No maintainer script runs. The packages that have one (`seatd`, `unattended-upgrades`, `fontconfig`, `fonts-dejavu-core`) do nothing that a fresh image needs: the unit link for seatd is made by the builder, the others only migrate old configuration.
4. The builder applies the setup in the table above, removes the other board's boot files, purges the other board's kernel, header and base packages (`board_foreign_kernels` in `scripts/rpi-boards.sh`, checked by the image check), and writes the board's `config.txt` lines from the table in `scripts/rpi-boards.sh`. rpi4 uses `kernel8.img` (package `linux-image-rpi-v8`), rpi5 uses `kernel_2712.img` (`linux-image-rpi-2712`).
5. `truncate`, `mke2fs -d` for the ext4 root, `mkfs.vfat` and `mcopy` for the boot partition, `sfdisk` for the table, with the disk id of the Lite image so the PARTUUID in `cmdline.txt` stays valid.

### What `debugfs rdump` loses

Measured on the Lite image, 74 120 entries. Run as a normal user it keeps modes, symlinks and times but fails to set the owner. Inside `fakeroot` the owner and group are kept, but the setuid and setgid bits are not (`sudo` came out as 0755), and device nodes are not created (`/dev` has 11 entries). The image has no file capabilities or other extended attributes (checked across 62 082 files). The builder therefore records the source table with `scripts/image-table.sh` (path, mode, owner, group for every entry, 2 seconds) and replays the 240 entries that need it with `chown` and `chmod` inside the same fakeroot session, and makes the device nodes with `mknod`. `scripts/check-rpi-image.sh` compares the finished image against that table.

The old builder could not be run here (arm64 root machine only), so no file by file comparison with its image exists. By construction both unpack the same debs on the same Lite root; the assembled image differs by the explicit set above (the old one ran `adduser`, `deb-systemd-helper` and `apt-get clean`), has no apt cache, and still carries the module trees of both Pi kernels in the root.

### Boot proof

`scripts/check-debian-image.sh --boot dist/rpi5/tvbench-rpi5.img` boots the assembled root under `qemu-system-aarch64 -M virt` with the Debian generic arm64 kernel (`TVBENCH_QEMU_KERNEL`, `TVBENCH_QEMU_INITRD`, `TVBENCH_QEMU_MODULES`). It reached ssh in 50 seconds and passed: ssh accepts the key, the key fingerprint equals the one given, kernel modules mounted, a DRM card, host keys generated by `tvbench-first-boot`, `ssh.service` active, `systemctl --failed` lists only the Pi EEPROM unit, `tvbench.service` active as user tvbench, the first frame marker, a persistent journal. Not proven in qemu and not run: V3D, vc4, HDR, hardware decode, CEC, the Pi kernel and firmware boot, the root resize on a real card. The image has not been flashed.

### Disk id and first boot grow

The image has one disk id that three places must agree on: the MBR bytes at offset 440 (little endian), `root=PARTUUID=<id>-02` in `cmdline.txt`, and `PARTUUID=<id>-01` and `-02` in `/etc/fstab`. The kernel resolves `PARTUUID=` as the disk id plus the partition number, so any difference leaves the initramfs looping on `/scripts/local-block`. The builder writes the Lite image's id into all three, and `scripts/check-rpi-image.sh` reads the id from the MBR bytes with `dd` and `od` (not from `sfdisk`) and compares it with `sfdisk`, `blkid`, `cmdline.txt` and both fstab lines.

Reproduced on a built file: the builder output agrees in all places (MBR bytes `ba f1 4f b1`, `sfdisk -J` `0xb14ff1ba`, cmdline and fstab `b14ff1ba`), so the builder, the `0x` prefix, the boot partition `dd` and the sparse `truncate` are not the cause. The only code in the image that changes the id is the stock initramfs: `local-bottom/set_partuuid` writes a random value from `/dev/hwrng` over bytes 440 to 443 and patches `cmdline.txt` and fstab, and `local-premount/resize_early` runs `parted resizepart`, both only when `/proc/cmdline` contains ` resize`. A card whose id was rewritten while the root never mounted, or a flash that did not write the first sector, shows the other id. `scripts/verify-card.sh` catches the flash case.

Decision: the builder removes the `resize` word, so the stock id rewrite never runs and the id stays the fixed build time value. The root is grown by `tvbench-grow-root.service` (`/usr/libexec/tvbench-grow-root`, from `scripts/units/`): it runs `sfdisk -N 2` with `, +` and `resize2fs` on the mounted root, refuses to continue if the disk id changed, logs `tvbench-grow-root: ...` lines to the journal, and does nothing once the partition fills the disk. Both tools are in the Lite image and the package depends on `fdisk`, `e2fsprogs` and `util-linux`. Nothing arm64 runs at build time. This is simpler to prove than the stock path: the id never changes, and the grow is a script that `scripts/test-debian-scripts.sh` runs on a file.

### What qemu can and cannot prove about the Pi boot

The Pi 2712 kernel and the image's own initramfs do start under `qemu-system-aarch64 -M virt` (kernel 6.18.65 rpt, `local-block` loop reached), but the initramfs has no virtio, NVMe or USB storage drivers (only the Pi SD controller `sdhci-of-dwcmshc`), so it never sees a disk and the root cannot be resolved. Tried with virtio-blk, virtio-scsi, NVMe and usb-storage. So the real initramfs root resolution cannot run under qemu.

Proven without the Pi: the three disk ids agree (`check-rpi-image.sh`), `blkid` reads the same id from the file that udev would use for `PARTUUID`, the initramfs id rewrite is gated on `resize` which is absent, the root boots to ssh and the tvbench session under a generic kernel (`--boot`), and the grow helper keeps the id and fills a file. Not provable without the Pi: the firmware reading `config.txt` and `cmdline.txt`, the Pi kernel finding the SD controller, device tree and overlays, `PARTUUID` resolution by the Pi kernel on the card, V3D and vc4, and the grow on a real card.

### Serial console and what to capture

`console=serial0,115200` is on the command line, so the Pi 5 prints the kernel and initramfs to the three pin debug UART header between the HDMI ports (3.3 V adapter, 115200 8N1, ground, TX and RX crossed). On a failed boot capture the whole log from the firmware line, the line `Begin: Running /scripts/local-block`, the `ALERT` text, and from the initramfs shell `cat /proc/cmdline`, `blkid`, `ls /dev/mmcblk* /dev/sd*`, `dmesg | tail -50`. Also read the card on another machine with `scripts/verify-card.sh`.

### Writing and verifying a card

```bash
scripts/flash.sh /dev/sdX
sync
sudo scripts/verify-card.sh dist/rpi5/tvbench-rpi5.img /dev/sdX
```

`tvbench-flash` already reads the card back and compares the sha256. `scripts/verify-card.sh` repeats it with the image, then compares the MBR disk id and the `cmdline.txt` root PARTUUID read from the card, and exits non zero on any difference. Reading a block device needs root, so run it as root; without root it prints the sudo line and exits 2 before any check. Run it before ejecting.

## Measured

Host: the x86_64 desktop, 48 threads, under a constant 50+ load from other work, `CARGO_BUILD_JOBS=3`, `nice 19`, a 12 GB cap, sccache present. Wall seconds and CPU seconds (user plus sys), one run each, so no A/A spread is known for the cold numbers. CPU time does not move with load; wall time here includes the load, so treat wall differences under about 10 percent as noise.

Before, with the scripts that existed:

| Step | Wall | CPU |
|---|---|---|
| `webos-build.sh`, cold target dir | 56 | 173 |
| `webos-build.sh`, one line change | 16 | 161 |
| aarch64 cross build of `tv-app` | not possible: pkg-config and the arm64 FFmpeg headers were missing, `build-deb.sh` refuses to build off an arm64 host, `build-debian-image.sh` needs an arm64 machine with root | none |

After, with `scripts/build`:

| Target | Cold wall | Cold CPU | One line change wall | One line change CPU | No change wall | Output |
|---|---|---|---|---|---|---|
| webos | 91 (includes the icon example) | 276 | 16 | 160 | 2.5 | 15 MB ipk |
| linux-aarch64 (two flavours, two debs) | 181 (includes the 16 s sysroot) | 587 | 67 | 485 | 25 | 11.2 MB and 11.7 MB debs |
| linux-x86_64 (two flavours, two debs, tarball) | 145 | 550 | 58 | 452 | 29 | 40.8 MB all |
| rpi5 image from the debs | 87 | 56 | not applicable | | | 3.8 GB sparse, 3.7 GB on disk |
| rpi4 image from the debs | 120 | 71 | not applicable | | | same |

The webOS one line rebuild equals the old script (15.7 against 15.8 s, same CPU). The old Debian image path needed an arm64 root machine and was never run on this desktop; the new image takes 1.5 to 2 minutes here, of which most is the 107 MB download and fakeroot file copying.

Reproducibility: two builds of the same commit give identical `SHA256SUMS` for webos (ipk), linux-aarch64 (both debs) and linux-x86_64 (both debs and the tarball). Before, the deb changelog used the current time (now `SOURCE_DATE_EPOCH`), and embedded build paths (now remapped). The images are not byte reproducible (ext4 and FAT timestamps and the dpkg status order are not fixed).

## Host facts

x86 desktop: gcc cross compilers for aarch64 and armv7, `clang`, `sccache`, `dpkg-deb`, `fakeroot`, `mcopy`, `sfdisk`, `mkfs.vfat`, `mke2fs -d`, `debugfs`, `qemu-system-aarch64`, rust std for aarch64, armv7, x86_64 windows msvc, apple darwin and ios. Missing and not needed: `mmdebstrap`, `debootstrap`, `zig`.

Mac (`ssh mac`): macOS 26 on an M1 Pro, Xcode 26.6, rust 1.99, targets aarch64 and x86_64 darwin, aarch64 ios and ios-sim installed, 42 GB free of 926 GB.

Windows box (`ssh win`): Windows 11, rust 1.100, Visual Studio 18 Build Tools with MSVC 14.44 and Windows SDK 10.0.26100, 146 GB free on C.

## Not done yet

| Target | State |
|---|---|
| ios | built on the Mac through `scripts/build ios` from a scratch copy (134 s cold, 30 MB binary, `build.json` and `SHA256SUMS` written, scratch deleted). Not signed, no `.app` yet: `scripts/ios-build.sh` still makes the app bundle |
| macos | `scripts/build macos` reaches cargo on the Mac and stops at FFmpeg: `ffmpeg-sys-next` finds no `pkg-config` or FFmpeg there (Homebrew has `ffmpeg` installed). Needs `PKG_CONFIG_PATH` or `FFMPEG_DIR` set for the Mac; no app bundle or dmg packager yet |
| windows | entry present, not run: `scripts/build` needs bash on the Windows box and an FFmpeg for `ffmpeg-sys-next`; no installer packager yet |
| Buildroot (`build-image.sh`, `build-bundle.sh`) | kept for the read only A/B and RAUC design until the Debian image passes the parity list in [debian-os.md](debian-os.md); no longer the default |
| `build-debian-image.sh` (root, nspawn) | superseded by `scripts/build rpi5`; kept until the new path is flashed once |

## Adding a target

1. Add a table to `targets.toml`.
2. Add a packager in `tools/xtask/src/main.rs` if the artifact type is new.
3. List its checks.
4. Add one line to the matrix in `.github/workflows/release.yml`.
5. Add a row to the table above.

Hardware results go in [status.md](status.md).
