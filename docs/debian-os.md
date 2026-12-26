# Debian OS

The Debian image is a Raspberry Pi OS Lite (Debian 13, trixie, arm64) image with the tvbench packages installed on top. The Buildroot image in [image.md](image.md) stays the flashed image until this one passes the parity list below. Nothing here has run on a Pi yet, see [status.md](status.md). The image is booted in qemu by `scripts/check-debian-image.sh --boot`, see Boot test below.

## Build

All of it runs inside an arm64 Linux machine as root. The scripts refuse to run on any other machine.

| Step | Command | Output |
|---|---|---|
| launcher binaries | cross build `tv-app` with `--features direct-drm` for `aarch64-unknown-linux-gnu` against an arm64 sysroot, or build natively in the arm64 machine | `tvbench`, `tvbench-cec`, `tvbench-bench` |
| packages | `TVBENCH_BIN_DIR=... TVBENCH_OS_BIN_DIR=... scripts/build-deb.sh` | `out/deb/tvbench_*_arm64.deb` (plain, no `os` feature), `out/deb/tvbench-os_*_arm64.deb` (the OS) |
| package check | `scripts/check-deb.sh plain.deb os.deb` | fails if the plain package holds OS code or the OS package lacks it |
| image | `TVBENCH_SSH_KEYS=key.pub scripts/build-debian-image.sh` | `out/tvbench-rpios-pi5.img` |
| image check | `scripts/check-debian-image.sh out/tvbench-rpios-pi5.img` | mounts the image read only and checks it |
| boot test | `scripts/check-debian-image.sh --boot out/tvbench-rpios-pi5.img` | boots the image in qemu and checks ssh, first boot, failed units and the launcher |
| repository | `TVBENCH_REPO_KEY_DIR=... TVBENCH_REPO_KEY_ID=... scripts/build-repo.sh` | `out/apt`, a static directory |
| script tests | `scripts/test-debian-scripts.sh` | bash, shellcheck, deb contents, maintainer scripts in a fake root, signed repository |

`build-deb.sh` refuses a binary that `file` does not report as aarch64. `build-debian-image.sh` downloads the official Lite image (about 536 MB) into `TVBENCH_CACHE_DIR`, checks its published sha256, unpacks a copy (3 GB, grown by `TVBENCH_GROW_MB`), loop mounts it, installs the two packages with apt inside `systemd-nspawn`, and writes the result. Apt takes the dependencies from the Debian and Raspberry Pi repositories, so the image build needs network access.

## Base image

Raspberry Pi OS Lite arm64 from `downloads.raspberrypi.com/raspios_lite_arm64/images/`, release 2026-12-05, Debian 13, kernel 6.18.65. The sha256 of the `.img.xz` is pinned in the script and was read from the `.sha256` file in that folder.

First boot on this image is cloud-init with the NoCloud source, `seedfrom: file:///boot/firmware`, set in `/etc/cloud/cloud.cfg.d/99_raspberry-pi.cfg` and read from `user-data`, `meta-data` and `network-config` on the boot partition. This was read from the image itself, because the Raspberry Pi documentation site refused automated reads.

The builder removes the three seed files, creates `/etc/cloud/cloud-init.disabled`, disables `userconfig.service`, `sshswitch.service` and `avahi-daemon.service`, and masks `getty@tty1.service` so no login prompt or user wizard appears. `scripts/check-debian-image.sh` mounts the finished image and asserts each of these.

## Paths

The Buildroot layout (read only root, a `/data` partition, `/boot` as the FAT partition) maps to a normal writable root.

| Buildroot | Debian |
|---|---|
| `/data/tvbench` | `/var/lib/tvbench`, a normal directory on the root |
| `/data/log/journal` | `/var/log/journal`, persistent |
| `/boot` | `/boot/firmware` |
| `/boot/tvbench.env`, `/boot/tvbench-wifi.conf` | `/boot/firmware/tvbench.env`, `/boot/firmware/tvbench-wifi.conf` |
| `data.mount`, `boot.mount` units | dropped from the unit dependencies |

`build-deb.sh` rewrites the paths in the units and helpers while staging, so the Buildroot overlay stays the single source. The root partition is grown to fill the card by `tvbench-grow-root.service`, which keeps the disk id fixed (see [build.md](build.md)); the stock `resize` word is not used because its initramfs script rewrites the disk id at random. There is no data partition and no `tvbench-growdata.service`.

## Flashing

The image is 4,185,915,392 bytes, so the card must be 8 GB or larger. The image has its own partition table (FAT boot partition and an ext4 root) and the root grows to the card on first boot (check the card with `scripts/verify-card.sh` before ejecting). The Pi 5 in use has a Buildroot card already in it, so flash a second card and keep that one as the way back. `TVBENCH_SSH_KEYS` must be the real public key, and `scripts/check-debian-image.sh` compares its fingerprint with the one in the image.

Read the key in the image without mounting it (the root partition starts at sector 1064960, byte 545259520):

```bash
debugfs -R "cat /root/.ssh/authorized_keys" "out/tvbench-rpios-pi5.img?offset=545259520" | ssh-keygen -lf /dev/stdin
```

`scripts/flash.sh` writes `out/tvbench-pi5.img` by default and refuses devices it does not accept, so it fits this image with `TVBENCH_IMAGE` set:

```bash
TVBENCH_IMAGE=out/tvbench-rpios-pi5.img scripts/flash.sh /dev/sdX
```

The plain alternative, with `sdX` replaced by the card as listed by `lsblk`:

```bash
sudo dd if=out/tvbench-rpios-pi5.img of=/dev/sdX bs=4M conv=fsync status=progress
```

## Packages

`tvbench-os` holds the four binaries (built with `--features direct-drm`, which implies the `os` feature, see [os-feature.md](os-feature.md)), the units (`tvbench`, `tvbench-cec`, `tvbench-display-check`, `tvbench-hdmi-link`, `tvbench-wifi`, `tvbench-boot-record`, `tvbench-boot-frame`, `tvbench-timeline`, `tvbench-launcher-failed` and `tvbench-splash`), the helpers in `/usr/libexec`, the seat udev rule, the crash sysctl, the journald drop in, the tmpfiles rule and the benchmark scenarios. Its maintainer scripts create the `tvbench` system user, add it to `video`, `audio`, `render`, `input` and `seat` when they exist, create the directories under `/var/lib/tvbench`, and enable the units. Purge removes the user and the data. It depends on ssh, unattended upgrades, fonts, htop and nano as well as the runtime libraries. The plain `tvbench` package for another distribution is built without the `os` feature, holds only the window binaries and the benchmark scenarios, and conflicts with `tvbench-os`. The image installs `tvbench-os` only.

I chose `dpkg-deb` over `cargo-deb` because the package takes three binaries, nine units and rewritten helper scripts from outside the crate, and `cargo-deb` handles one crate with static asset lists.

Depends, with the versions the Debian trixie and Raspberry Pi indexes gave when the image was built:

| Package | Version |
|---|---|
| seatd, libseat1 | 0.9.1-1 |
| libvulkan1 | 1.4.309.0-1 |
| mesa-vulkan-drivers | 26.2.8-1~bpo13+0~rpt1 (Raspberry Pi repository) |
| libgstreamer1.0-0, libgstreamer-plugins-base1.0-0 | 1.26.2 |
| gstreamer1.0-plugins-base | 1.26.2-1+rpt3+deb13u2 |
| gstreamer1.0-plugins-good | 1.26.2-1+deb13u2 |
| gstreamer1.0-plugins-bad | 1.26.2-3+rpt4+deb13u3 |
| gstreamer1.0-libav | 1.26.2-1+deb13u1 |
| gstreamer1.0-alsa | 1.26.2-1+deb13u2 |
| v4l-utils (cec-ctl) | 1.30.1-1 |
| network-manager | 1.52.1-1+rpt4 |
| libglib2.0-0t64, libc6, libgcc-s1, libdrm2, libudev1, xkb-data, adduser | from `readelf` of the binaries and the index |
| openssh-server | 1:10.0p1-7+deb13u4 |
| unattended-upgrades | 2.12 |

Lintian on both packages reports only warnings: `maintainer-script-calls-systemctl` in `prerm`, which stops the kiosk before removal on purpose, and `no-manual-page` for the three binaries.

## Kernel and drivers

The image carries `linux-image-rpi-2712` 6.18.65. Its modules include `vc4`, `v3d`, `rpi-hevc-dec` and `cec`, which `scripts/check-debian-image.sh` asserts. Whether HEVC decodes through V4L2 stateless on a Pi 5, the 10 bit HDMI link and CEC standby are not verified on hardware.

## Updates and recovery

Updates are apt. `unattended-upgrades` is installed for security updates and nothing upgrades on its own beyond that. A bad upgrade is undone over ssh with `apt install package=oldversion`. Old packages stay in `/var/cache/apt/archives` until `apt clean`. There is no pre upgrade snapshot in this image. The Settings Updates rows and the root helper are described in [updates.md](updates.md).

## App repository

`scripts/build-repo.sh` writes a static apt repository with reprepro: `dists/stable/InRelease` signed with the key in `TVBENCH_REPO_KEY_DIR`, a `pool/`, and `tvbench-archive-keyring.pgp`. The key directory must be outside this repository, and the script refuses a directory inside it. The `tvbench-os` package ships `/etc/apt/sources.list.d/tvbench.sources` (https://apt.v0l.io, suite `stable`) and its key at `/usr/share/keyrings/tvbench-archive-keyring.pgp`, both from `dist/apt`. Releases are published there by the release workflow, and the box takes them with the Settings Updates rows or `apt upgrade`.

## Licence of the image

The launcher is MIT. It links FFmpeg, ALSA, GLib and libc dynamically. Debian's `libavcodec61` is a GPL build, so the combined image is not LGPL only. The Buildroot image stayed LGPL by keeping FFmpeg GPL options off. An LGPL FFmpeg is lumina's `scripts/build-ffmpeg.sh`; this image uses Debian's FFmpeg until that is packaged, and the licence for redistribution of the whole image is GPL for that part.

## Boot test

A Pi 5 cannot be emulated, so `scripts/qemu-boot-debian.sh` boots the same root partition under `qemu-system-aarch64 -M virt` with the kernel, initrd and modules of the Debian generic arm64 cloud image (`TVBENCH_QEMU_KERNEL`, `TVBENCH_QEMU_INITRD`, `TVBENCH_QEMU_MODULES`). The image is a virtio disk behind a qcow2 overlay, so it is never written. User networking forwards `127.0.0.1:$SSH_PORT` to port 22, a virtio-gpu gives cage a display, and the serial console goes to `serial.log`. Four units that need the Pi are masked on the kernel command line: `boot-firmware.mount`, `rpi-setup-loop@var-swap`, `systemd-zram-setup@zram0` and its swap. The modules are mounted from a second disk because the generic initrd carries only the boot modules. `modules-load=virtio_gpu` loads the display driver because the Pi's `tvbench-display-check` only waits for `vc4`.

`--boot` then proves from outside: ssh as root with the key in `~/.ssh/agents` (or `TVBENCH_SSH_KEY`) and its fingerprint equal to the image's authorized key, host keys present, `ssh.service` active, `tvbench-first-boot.service` ran, `systemctl --failed` lists only units named in `TVBENCH_PI_ONLY_UNITS` (default `rpi-eeprom-update.service`, which needs the Pi EEPROM), `tvbench.service` active and running as user `tvbench`, the first frame marker, and a persistent journal. Run it in the arm64 builder or directly on any Linux host with qemu: it needs no root and no mounts.

Proven in qemu: ssh with the user's key, first boot key generation, the unit and group set, journald persistence. The launcher starts without cage and presents through KMS. Under qemu on virtio-gpu there is no V3D, so it takes the dumb buffer readback path and wrote the first frame marker once the virtio-gpu module was loaded; the launcher waits up to `TVBENCH_CARD_WAIT_SECS` (default 60) for a DRM card, because the module loads after the unit starts. The qemu harness used to mask `boot-firmware.mount` on the kernel command line. `local-fs.target` requires that mount, so a masked unit made systemd refuse the whole target in about two boots out of three, and the generated `usr-lib-modules-*.mount` for the modules disk then never started, so `virtio_gpu` never loaded and `/dev/dri` never existed. The harness now leaves it unmasked: the mount comes from `/etc/fstab` and the virtual disk has the same boot partition. `check-debian-boot.sh` asserts that the modules mount is active and that a DRM card appears within 60 s, with a clear failure line instead of a timeout.

Image `f73ac4fce3d6018459b9563a3d6040f36cfe11cc3969b29a5882608d7d9ea1e8` (the debs of the final head, no cage) through `scripts/check-debian-image.sh --boot`, three runs in a row on the same image, each exit 0 with ssh accepting the key, the modules mount active, a DRM card present, `tvbench.service` active as user tvbench and the first frame marker `/run/tvbench/first-frame` present. Proven only on the Pi: V3D and vc4, HDR and the 10 bit link, HEVC hardware decode, CEC, the Pi kernel and firmware, the root resize on a real card.

## Known failures

The first image booted on a Pi 5 with ping but no open TCP port and no launcher. The qemu boot of that image showed both causes:

```
ssh.service: Failed to start OpenBSD Secure Shell server
ls: cannot access '/etc/ssh/ssh_host_*': No such file or directory
tvbench.service: Failed to determine supplementary groups: No such process
tvbench.service: Failed at step GROUP spawning /usr/bin/install: No such process
tvbench.service: Control process exited, code=exited, status=216/GROUP
```

- The image ships no ssh host keys and `/etc/machine-id` is empty but present, so Debian's `ConditionFirstBoot` key generation never runs. The fix is `tvbench-first-boot.service`, keyed on the missing `/etc/ssh/ssh_host_ed25519_key` file, `Before=ssh.service`, running `ssh-keygen -A`.
- The Buildroot unit named a group `seat` that Debian does not have (seatd runs with `-g video`). The group is dropped from the unit and the postinst. `check-debian-image.sh` now fails when a tvbench unit names a group missing from the image's `/etc/group`.

`/etc/tvbench` does not exist on purpose: configuration is in `/var/lib/tvbench/config` and the optional `/boot/firmware/tvbench.env`.

## Boot test

`scripts/check-debian-image.sh --boot image.img` boots the image under `qemu-system-aarch64 -M virt` through `scripts/qemu-boot-debian.sh`. A Pi 5 cannot be emulated, so it boots the image's own root partition (`root=/dev/vda2`) with the Debian generic arm64 kernel and initrd from the Debian cloud image, the kernel modules of that kernel as a second read only disk, user networking with `hostfwd` to port 22, `virtio-gpu-pci` and a serial log. Run it inside an arm64 machine with TCG and give it minutes. It needs the private key matching `TVBENCH_SSH_KEYS` (default `~/.ssh/agents.pub`, key `~/.ssh/agents`).

The boot units that need the Pi (the swap file loop and zram swap) are masked on the kernel command line, because the generic kernel has no Pi device tree and no `/dev/mmcblk0p1`.

It asserts: ssh answers and accepts the key (fingerprint equal to the key file), `ssh.service` and `tvbench-first-boot.service` are active, `systemctl --failed` lists only `rpi-eeprom-update.service` (it needs the Pi EEPROM), `tvbench.service` is active, runs as user `tvbench` and writes `/run/tvbench/first-frame` through the direct display path (no cage), and `/var/log/journal` exists.

Proven in qemu: units, users and groups, ssh and its host keys, the tvbench start path through seatd. The qemu boot test has not run without cage. Proven only on a Pi: V3D, HDR and the 10 bit link, HEVC hardware decode, CEC, the Pi kernel and firmware boot, the root resize on a real card, the boot partition mount.

`/etc/tvbench` is not used: configuration lives in `/var/lib/tvbench/config` and `/boot/firmware/tvbench.env`.

## Known failures

First Debian image on a Pi 5, found by reading the Pi's journal and reproduced under qemu:

| Symptom | Cause | Fix |
|---|---|---|
| nothing listens on port 22, ssh.service failed | `/etc/ssh` had no host keys. Raspberry Pi OS makes them in `regenerate_ssh_host_keys` and `sshd-keygen`, both guarded by `ConditionFirstBoot=yes`, which is false because the image already has `/etc/machine-id`. `sshd: no hostkeys available` | `tvbench-first-boot.service` runs `ssh-keygen -A` before `ssh.service` whenever `/etc/ssh/ssh_host_ed25519_key` is missing |
| tvbench.service `status=216/GROUP`, `Failed to determine supplementary groups` | the unit listed the group `seat`, which does not exist on Debian (the seatd package has no such group, seatd serves the `video` group) | `build-deb.sh` drops `seat` from `SupplementaryGroups` and the postinst, and `check-debian-image.sh` checks that every group a tvbench unit names exists in the image's `/etc/group` |

## Parity checklist


| Row | Check |
|---|---|
| boots to the launcher with no login prompt flash | on the box: boot with a screen attached and watch tty1 until the first frame |
| kiosk with the transparent cursor | on the box: move a mouse, no cursor is drawn |
| CEC and standby follow the TV | `scripts/check-cec.sh` on the box, then power the TV off and on |
| HDR | play an HDR10 clip, read `/var/lib/tvbench/diag` for the link record |
| HEVC hardware decode with software fallback | play an HEVC clip and read the player diagnostics for `rpi-hevc-dec` |
| wifi, ethernet and the setup wizard | join wifi from `/boot/firmware/tvbench-wifi.conf`, unplug and replug ethernet, run the wizard |
| ssh key login | `ssh root@tvbench` with the key from `TVBENCH_SSH_KEYS`, password login refused |
| persistent journal | reboot and read `journalctl -b -1` |
| first boot time against the Buildroot timeline | `scripts/boot-timeline.sh` on the box, report the numbers |
| the benchmark tool | `tvbench-bench` as in [benchmark.md](benchmark.md) |
| recovery | `apt install package=oldversion` over ssh after an upgrade |
