# Boot time

Goal (plan S15): home screen in under 10 seconds from power on on a Raspberry Pi 5.

**The numbers below come from qemu on the desktop build host. That is not a Pi 5.** It has a different CPU, a virtio disk with no SD card latency, no Pi firmware and bootloader stage, and a launcher that renders with llvmpipe on the CPU instead of V3D. The absolute numbers are NOT the budget and say nothing about whether a Pi 5 makes 10 seconds. What the qemu path is good for is finding what is serial and what waits, and checking that a change moves the order of things. The 10 second figure is unverified until someone runs the stopwatch steps at the end.

## How the timeline is captured

- `tvbench-timeline.service` (`/usr/libexec/tvbench-timeline`) waits for `/run/tvbench/first-frame`, the marker the launcher writes after it has presented its first frame (the same marker `tvbench-markgood` waits for). Then it prints, to the serial console and the kernel log, the systemd monotonic timestamps of the main units: when each was started, when it became active and when its main process was exec'd. It runs niced and is not in anyone's way. It stops waiting after 25 seconds and says so.
- `scripts/boot-timeline.sh LABEL [RUNS]` boots the qemu image RUNS times (default 3) with `scripts/qemu-boot.sh` and prints one line per boot: kernel time, systemd start, launcher exec and first frame. All times are seconds since the kernel started. `BOOT_CMDLINE` replaces the kernel command line and `BOOT_APPEND` adds to it.
- `printk.time=1` and `systemd.log_level=debug` through `BOOT_APPEND` give the kernel and systemd line timestamps used to find the gaps.

Setup for every row: `BOOT_ENV="TVBENCH_SKIP_SETUP=1"`, 4 vCPUs, 3 GB, the qemu `virt` machine, the desktop was busy with other builds while this ran (load average 6 to 9 on 48 cores), so run to run noise is real.

## What the first measurement showed

Kernel to `/sbin/init` is under 0.4 s here. Before the first trim, serial and waiting steps in userspace were:

| Step | Seen at (s) | Note |
|---|---|---|
| `Run /sbin/init` | 0.38 | kernel done, root mounted from squashfs |
| systemd first unit output | 2.09 | 1.7 s inside systemd before the first line (qemu, generator and manager setup) |
| journald up | 2.8 to 3.4 | |
| udevd up | 3.1 to 3.9 | |
| `tvbench-growdata` | starts 3.8 to 4.3, held `data.mount` and `local-fs.target` until about 5.7 to 6.2 | runs sfdisk, partx, e2fsck, resize2fs before the data partition may mount: on the critical path |
| `systemd-fsck` of `/data` | about 6.6 to 6.9 | fstab pass 2 ran a full check before the mount |
| `data.mount` | 5.5 to 6.3 | the launcher is `After=data.mount` |
| `tvbench-cec` | 3.8 to 6.4 | ordered `Before=tvbench.service`, with `After=udev-settle` |
| `systemd-networkd` plus `NetworkManager` | both run | two network managers, networkd was only there as a default |
| `NetworkManager` | started 6.2, active 8.4 | after the launcher, not before: nothing waits for it. `NetworkManager-wait-online` and `network-online.target` never start. |
| `systemd-timesyncd` | 3.5 to 4.1 | not blocking: it is in `sysinit` but the launcher does not wait for time sync |
| `tvbench.service` exec (launcher) | 5.8 to 6.8 | |
| first frame | 20.2 to 21.2 | about 14 s after the launcher starts |

Units that were suspected and found not to be on the path: `NetworkManager-wait-online`, `network-online.target`, `systemd-udev-settle` (only pulled in by CEC ordering, which had no effect), `rauc.service` and `tvbench-markgood.service` (Pi image only, both are `multi-user.target` wants with no unit after them, so not measurable in the qemu image, which has neither).

The largest item is the 14 s from launcher start to first frame. In qemu that is cage plus the launcher software rendering the Home screen with llvmpipe on 4 busy vCPUs, so it is a qemu artefact: on the Pi 5 it is V3D. It is the number to read first on the real device. No change in this issue touches the launcher's own startup.

## Changes, one commit each

All rows are 3 boots, values are launcher exec / first frame in seconds.

| Run | Boot 1 | Boot 2 | Boot 3 | Spread of first frame |
|---|---|---|---|---|
| base (A/A control, three boots of the same image) | 6.80 / 21.22 | 6.12 / 20.36 | 5.85 / 20.17 | 1.05 s |
| growdata after boot, no e2fsck in it | 6.11 / 20.05 | 6.18 / 19.70 | 6.43 / 20.39 | 0.69 s |
| CEC no longer ordered before the launcher | 6.27 / 19.76 | 6.11 / 18.95 | 6.20 / 19.31 | 0.81 s |
| systemd-networkd masked | 6.18 / 19.64 | 5.99 / 19.15 | 5.99 / 19.24 | 0.49 s |
| control for the cmdline change (same image) | 6.08 / 19.38 | 6.02 / 18.56 | 5.81 / 19.21 | 0.82 s |
| quiet kernel and systemd status off | 5.88 / 18.66 | 5.81 / 18.89 | 6.09 / 19.82 | 1.16 s |
| no fsck of `/data` (fstab pass 0) | 5.73 / 19.06 | 5.84 / 18.98 | 6.09 / 19.38 | 0.40 s |

Run to run noise on this busy host: first frame spread 0.4 to 1.2 s, launcher exec spread about 0.3 to 0.95 s. A change counts only when it beats that spread. Judged that way:

- No single step beats the spread on first frame. Each is a half second or less.
- Over the whole series the mean first frame goes from 20.58 s to 19.14 s (1.4 s), and the mean launcher exec from 6.26 s to 5.89 s (0.4 s). The first is a little over one spread of the base control, the second is inside it. Treat this as a small improvement in qemu, not a proven one.
- `NetworkManager` active moved from about 8.4 s to about 6 to 7 s and `multi-user.target` came up earlier, but nothing user visible waits for it.

What each change does, and why it matters more on a Pi than the qemu row suggests:

1. **growdata** is now `WantedBy=multi-user.target`, `After=data.mount`, niced and idle IO class, and no longer runs `e2fsck`. Before, the data partition could not mount until sfdisk, partx, e2fsck and resize2fs had finished. On a real SD card with a large partition, that resize is the slowest step by far and only happens once, at first boot. The `e2fsck -fp` was dropped because resize2fs grows a mounted ext4 online and does not need it (it also would refuse a mounted filesystem).
2. **CEC** no longer has `Before=tvbench.service`. It still wakes the TV, in parallel, niced. The `Wants=tvbench.service` link is gone, the launcher is wanted by `multi-user.target` on its own.
3. **systemd-networkd masked.** NetworkManager does the network, networkd and its wait-online were a second manager. DHCP in qemu still gets `10.0.2.15` from NetworkManager.
4. **Pi cmdline**: `loglevel=4` on both slots (`cmdline-a.txt`, `cmdline-b.txt`), without `quiet` and `systemd.show_status=0`. They were removed in issue 2037 so a boot failure shows on the TV until a real Pi 5 has booted this image once. Put `quiet` back after that if the UART cost matters (it was worth about 1.2 s in qemu).
5. **fstab pass 0** for `/data`: no fsck at boot, a power cut during a write is repaired by ext4's journal replay on mount.

Not changed on purpose:

- The launcher does not wait for the network. `tvbench.service` has no `network-online.target` and `NetworkManager-wait-online` is not enabled. The launcher already handles a missing server. First boot setup only holds its Starting screen for `LINK_GRACE_SECS` (3.4 s, the launcher to NetworkManager gap of 8.4 s minus 6.0 s plus one poll) so a cable still negotiating is not mistaken for no cable, and it keeps polling the link after that (see `docs/pi5.md`).

Measured link time: the launcher prints one journal line when the wired link first reads up, `setup: wired link up N.N s after launcher start, source carrier|nmcli, interface NAME`. On the Pi it is in `journalctl -u tvbench.service | grep 'setup: wired link'`. In the qemu guest (virtio NIC, interface `enp0s2`) it read `0.0 s` with the link up from the start, so qemu gives no worst case. With the link forced down and raised by the monitor, the screen went Checking your network, Choose your wifi, then No server found (discovery) within one poll, and the line read `28.3 s ... source carrier, interface enp0s2`, which is only the delay the test chose. The real Pi 5 value comes from the first flash and replaces the derived 3.4 s if it is longer.
- No initramfs exists: the kernel mounts the squashfs root directly from the partition.
- `console=tty1` stays: it does not cost time in the qemu run and it is what shows messages on the TV if the launcher fails.
- `tvbench-markgood` still waits for the first frame file and for `rauc.service`, the 90 second trial timeout is unchanged, `rauc.service` is still wanted by `multi-user.target`. All are off the launcher's path (nothing is ordered after them).

## Pi 5 stopwatch steps

1. Flash `out/tvbench-pi5.img` to a card, put it in a Pi 5 on an HDMI TV, with ethernet or wifi set up already so the first boot setup screen does not appear (or accept that the setup screen is the first frame, since it is also a frame).
2. Boot once to let the data partition grow, then power off.
3. Phone stopwatch: start it at the moment power is applied (plug in the supply) and stop when the Home screen is drawn. Do it 5 times and write down all 5, since a card and TV vary.
4. For the split, connect the debug UART (`ttyAMA10`, 115200 8N1) or, after boot, read `journalctl -b -o short-monotonic -u tvbench-timeline` or `journalctl -k | grep tvbench-timeline`. The lines `first_frame=NN.NNs`, `unit=tvbench.service ... exec=` and `init_start=` are seconds since the kernel started. The number the stopwatch shows minus `first_frame` is the time before the kernel started.
5. That time before the kernel is the Pi 5 firmware: the SoC boot ROM, the EEPROM bootloader, reading `autoboot.txt` and `config.txt`, loading `Image` and the device tree, and the HDMI handover. The image cannot change it except by `config.txt` options (for example `boot_delay=0`, which is already the default) and the EEPROM settings, which are not part of this image. Expect a few seconds, and the stopwatch minus `first_frame` is how to find out.
6. Report: stopwatch times, `first_frame`, `exec=` of `tvbench.service`, and `systemd-analyze` is not in the image, so use the timeline lines.

## Issue 2037: cursor only and reboot on the Pi 5

Cause, proven: the kernel built every module as `.ko.xz` (1899 of 1899) but the image kmod 34.3 is `-XZ +ZLIB -ZSTD`. Run on `vc4.ko.xz` with the same options, `modinfo` fails with `could not get modinfo from 'vc4': Function not implemented`, and `modprobe -n` plans an `insmod` of the `.ko.xz` files that the kernel (no `CONFIG_MODULE_DECOMPRESS`) cannot load. So vc4 and v3d never load, no `/dev/dri/card0`, cage cannot start. qemu does not need those modules. qemu-user is not installed, so the proof used kmod 34.3 built from the Buildroot source tree with `-Dxz=disabled -Dzstd=disabled`.

Fix: `linux.fragment` sets `# CONFIG_MODULE_COMPRESS is not set` (this kernel has no `MODULE_COMPRESS_NONE`, the choice only exists under `MODULE_COMPRESS`). All 1899 modules are plain `.ko` now. The squashfs root went from 107376640 to 106033152 bytes (the root is xz compressed anyway), the image stays 377489408 bytes, 90 percent of the 400 MB budget.

Guards: `scripts/check-modules.sh` (run by `build-image.sh pi5` and by hand on a target tree) fails if any module is in a compression the image kmod lacks, if a plain module is not an ELF or modinfo cannot read it, if `modules.dep` names a missing file, or if vc4, v3d or drm_dma_helper are missing. `scripts/test-boot-units.sh` (CI job image-checks) checks the cmdline files and runs `tvbench-display-check` against fakes.

`tvbench-display-check.service` waits until 15 s of uptime, and if no `/dev/dri/card*` exists prints one line on tty1, the journal and kmsg with the `modprobe -v vc4` result and the last vc4, v3d and drm dmesg lines. It never reboots.

Watchdog: `RuntimeWatchdogSec=20` only makes PID 1 ping the hardware watchdog, it reboots only if systemd itself hangs, not when a service loops. `tvbench.service` has `StartLimitBurst=5` in 60 s with the default `StartLimitAction=none`, so a looping launcher ends up failed and shows its error on tty1, no reboot. The only deliberate reboot is `tvbench-markgood` after 90 s without a first frame, and only on a tryboot (trial) boot. `test-boot-units.sh` fails if any unit gets a reboot failure action.

Checked statically and found fine: the tvbench user is in video, audio, render, input and seat in the built `/etc/group`; udev rules give `/dev/dri/card*` group video and `renderD*` group render mode 0666; `seatd -g seat` allows char-drm and tty; `XDG_RUNTIME_DIR=/run/tvbench` is a RuntimeDirectory; `LIBSEAT_BACKEND=seatd`; cage, libwlroots-0.20, libseat, libgbm with `gbm/dri_gbm.so`, `libgallium` (v3d) and the Broadcom Vulkan ICD are in the target; `config.txt` has `dtoverlay=vc4-kms-v3d` and the overlay file is in the firmware dir; the kernel has `DRM_VC4=m`, `DRM_V3D=m`, `CLK/RESET_RASPBERRYPI=y`. No further bug found.

Still unverified until a real Pi 5 boots it: that vc4 and v3d load and probe on HDMI, that cage starts on V3D, that the 4 KB page kernel and Mesa get a frame, and the new modules in the real initial coldplug.

## Pi 5 image after these changes

`out/tvbench-pi5.img` is 377489408 bytes (360.0 MiB), 90 percent of the 400 MB (419430400 byte) budget, squashfs root 107376640 bytes. sha256 `de54af304bcd0a509f538adcd0ee8b96eab9b15e9f3e9f64c0c8aa19501a15e1`. The built image was inspected: both cmdline files carry `quiet loglevel=3 systemd.show_status=0`, networkd is masked, growdata has no `e2fsck`, and `rauc.service`, `tvbench-markgood.service`, `tvbench-cec.service` and `tvbench-timeline.service` are in `multi-user.target.wants`. It was not booted.

## Left for the Pi

- The real number. Under 10 seconds from power on is NOT claimed here, and the qemu rows show nothing about it.
- First frame time after the launcher starts on V3D (the qemu value is llvmpipe).
- Whether online growdata is safe on a real card: sfdisk and partx on the disk of a mounted data partition, then resize2fs online. The qemu image has no spare room, so growdata took its "nothing to grow" path and the grow itself was not run.
- The effect of `quiet` on the real 115200 baud UART.

## Finding out why it restarted

Issue 2079. The user saw the screen go black for a second and the setup screen start over, so the launcher (or cage) crashes and systemd restarts it after 2 seconds. A board reboot would show the Raspberry Pi logo first. The image now keeps the evidence.

What is kept, all on the data partition under `/data/tvbench/diag`, with a copy of the newest on the FAT partition so it can be read in a PC:

- The journal is persistent (`/data/log/journal`, bind mounted on `/var/log/journal`, `Storage=persistent`, journald's own default limits).
- `launcher-crashes.txt`: one block per launcher stop that was not a clean exit, with the time, the result, the exit code or signal, the restart count and the last 50 journal lines of `tvbench.service` (cage's stderr is in there). The newest block is copied to `/boot/tvbench-diag/last-launcher-crash.txt`.
- `panic.txt`: written by the launcher's panic hook with the thread, place, message, uptime and a backtrace.
- `cores/`: core dumps, written by `/usr/libexec/tvbench-core`. One dump is capped at 1/40 of the data partition and only the two newest are kept.
- `boot-N.txt` and `/boot/tvbench-diag/last-boot.txt`: the boot record, written at every boot.
- `pstore-N/`: kernel panic logs from RAM (`dtoverlay=ramoops` in `config.txt`), saved at the next boot and cleared. A hard reset from power loss leaves nothing here.

## Reading it

Put the card in a PC. Open the first (FAT) partition and read `tvbench-diag/last-boot.txt` and `tvbench-diag/last-launcher-crash.txt`. For more, mount the data partition (ext4) and read `tvbench/diag`, and use `journalctl -D log/journal --list-boots`.

Lines of the boot record:

| Line | Meaning |
|---|---|
| `previous_boot_shutdown` | `clean`, `unclean` (power was cut or the box reset), `none` (first boot) |
| `previous_boot_launcher_restarts` | the restart counter systemd logged in the previous boot |
| `previous_boot_launcher_last_exit` | the last exit or failure line of `tvbench.service` |
| `previous_boot_first_frame_uptime` | uptime in seconds when the launcher first drew a frame |
| `previous_boot_undervoltage_events` | kernel undervoltage messages in the previous boot |
| `previous_boot_growdata` | the last growdata line |
| `last_panic` | first line of `panic.txt` |
| `pstore_files_saved` | kernel crash logs recovered from RAM |
| `reset_reason` | firmware values from the device tree when present |
| `undervoltage_now` | `1` or `0` from the `rpi_volt` hwmon, `unknown` if absent |

After 3 launcher stops within 60 seconds the screen shows `The launcher stopped N times: see /boot/tvbench-diag` instead of a blank screen. Settings has a System row with the uptime, boot count, previous boot, launcher restarts and the undervoltage flag.

One question for the user: does the Raspberry Pi rainbow or boot logo appear at each restart (a real reboot), or does the screen only go black for a second and the setup screen come back (a launcher restart)? The user has said it is the second.

Proof in qemu (`scripts/qemu-boot.sh` with `BOOT_APPEND=tvbench.proof=crash`, the proof unit only exists in the qemu image): five `kill -SEGV` of the launcher give five blocks in `launcher-crashes.txt` with `exit_status=SEGV`, `NRestarts=5`, then `start-limit-hit`, the screen line after the third, a core dump per crash, and the next boot's record says `unclean`. `scripts/test-boot-units.sh` runs the scripts against fakes. The panic file is tested by `crates/tv-app/tests/diag.rs`.

## SSH

The image runs dropbear (`tvbench-ssh.service`, port 22, up before and independent of the launcher). Login is by public key only, as root: password logins are off (`-s`, `-g`) and the root password stays locked. Keys are never committed. Build with a file of public keys, one per line:

```
TVBENCH_SSH_KEYS=/path/to/keys.pub scripts/build-image.sh pi5
ssh root@tvbench journalctl -u tvbench -n 50
```

The keys land in `/root/.ssh/authorized_keys` on the read only root. With the variable unset the image has no keys and nobody can log in. The host key is made on first start in `/data/tvbench/ssh/dropbear_ed25519_host_key`, so it survives reboots and updates. `scripts/check-ssh.sh` checks the build target.
