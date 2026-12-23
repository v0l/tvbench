# Boot

What runs at boot, how to measure it, and where the evidence of a bad boot is kept. Numbers measured on a Pi are in [status.md](status.md). Timings from qemu on a desktop show only what is serial and what waits, not the Pi budget.

## Order

1. Firmware reads `autoboot.txt`, picks a boot partition, loads `Image`, the device tree and the matching command line ([updates.md](updates.md)).
2. The kernel mounts the squashfs root directly, with no initramfs.
3. systemd starts journald and udevd, mounts `/data`, then starts `seatd`, `tvbench.service` (cage by default, or the launcher on the display directly, see image.md), `NetworkManager`, `tvbench-cec`, `tvbench-markgood`, `rauc`, `tvbench-timeline` and `tvbench-growdata`.
4. The launcher presents its first frame and writes `/run/tvbench/first-frame`. Mark good and the timeline tool wait for that file.

The launcher does not wait for the network. `tvbench.service` has no `network-online.target` and `NetworkManager-wait-online` is off. The launcher handles a missing server, and first boot setup holds its Starting screen only for a short link grace.

## What was cut and why

Growdata runs after `/data` mounts, niced, and no longer runs `e2fsck` (resize2fs grows a mounted ext4 online). CEC is no longer ordered before the launcher and wakes the TV in parallel. `systemd-networkd` is masked because NetworkManager does the network. `/data` has fstab pass 0, so no fsck at boot and ext4 replays its journal on mount. Each step is worth half a second or less. Both images take their kernel command line words from `scripts/boot-cmdline.conf` (`console=tty1`, `quiet` and `systemd.show_status=0` dropped, `loglevel=4 logo.nologo vt.global_cursor_default=0` added), so nothing writes to the screen and a boot failure is read from the serial console or the journal; `scripts/test-boot-units.sh` checks this. Both images enable `tvbench-splash.service`, which paints the wordmark on `/dev/fb0`, puts `/dev/tty1` in graphics mode so the boot log behind it cannot draw, and exits when `/run/tvbench/first-frame` appears. `tvbench-display-check` and `tvbench-launcher-crash` call `tvbench-splash release` before printing a failure on tty1.

## The timeline tool

`tvbench-timeline.service` (`/usr/libexec/tvbench-timeline`) waits for the first frame file, then prints to the serial console and kernel log the systemd monotonic timestamps of the main units: started, active and main process exec. It stops waiting after 25 seconds and says so.

`scripts/boot-timeline.sh LABEL [RUNS]` boots the qemu image RUNS times (default 3) with `scripts/qemu-boot.sh` and prints kernel time, systemd start, launcher exec and first frame per boot, in seconds since kernel start. `BOOT_CMDLINE` replaces the kernel command line and `BOOT_APPEND` adds to it. Run to run noise on a busy host is about a second, so a change counts only when it beats the spread of an A/A control.

On a Pi:

1. Flash, boot once so the data partition grows, power off.
2. Start a stopwatch when power is applied and stop it when Home is drawn. Do it 5 times.
3. For the split read `journalctl -b -o short-monotonic -u tvbench-timeline` or the UART (`ttyAMA10`, 115200 8N1). The `first_frame=`, `unit=tvbench.service ... exec=` and `init_start=` lines are seconds since kernel start. Stopwatch minus `first_frame` is the firmware time, which the image can change only through `config.txt` and EEPROM settings.
4. The launcher logs `setup: wired link up N.N s after launcher start`: `journalctl -u tvbench.service | grep 'setup: wired link'`.

## Crash evidence

Everything is kept on the data partition under `/data/tvbench/diag`, with a copy of the newest on the FAT partition so a PC can read it.

- The journal is persistent (`/data/log/journal`, `Storage=persistent`).
- `launcher-crashes.txt`: one block per launcher stop that was not a clean exit, with the time, result, exit code or signal, restart count and the last 50 journal lines of `tvbench.service`. The newest block is copied to `/boot/tvbench-diag/last-launcher-crash.txt`.
- `panic.txt`: written by the launcher's panic hook with thread, place, message, uptime and a backtrace.
- `cores/`: core dumps from `/usr/libexec/tvbench-core`, one capped at 1/40 of the data partition, the two newest kept.
- `boot-N.txt` and `/boot/tvbench-diag/last-boot.txt`: the boot record, at every boot.
- `boots.txt`: one line per boot for the last 50, with the last 10 in `/boot/tvbench-diag/boots.txt`.
- `pstore-N/`: kernel panic logs from RAM (`dtoverlay=ramoops`), saved at the next boot. A power loss leaves nothing.
- `hdmi.txt`: the HDMI mode, bit depth and colour format from `tvbench-hdmi-link.service`.
- `cec.txt`: CEC state, 15 s, 45 s and 135 s after boot.

To read it, put the card in a PC, open the first (FAT) partition and read `tvbench-diag/last-boot.txt` and `last-launcher-crash.txt`. For more mount the ext4 data partition and use `journalctl -D log/journal --list-boots`.

| Boot record line | Meaning |
|---|---|
| `previous_boot_shutdown` | `clean`, `unclean` (power cut or reset), `none` (first boot) |
| `previous_boot_launcher_restarts` | the restart counter systemd logged |
| `previous_boot_launcher_last_exit` | the last exit or failure line of `tvbench.service` |
| `previous_boot_first_frame_uptime` | uptime when the launcher first drew a frame |
| `previous_boot_undervoltage_events` | kernel undervoltage messages |
| `previous_boot_growdata` | the last growdata line |
| `last_panic` | first line of `panic.txt` |
| `pstore_files_saved` | kernel crash logs recovered from RAM |
| `watchdog_bootstatus` | `bootstatus` of watchdog0, nonzero when the last reset came from the watchdog |
| `reset_reason` | firmware values from the device tree when present |
| `undervoltage_now` | `1` or `0` from the `rpi_volt` hwmon, `unknown` if absent |

After 3 launcher stops within 60 seconds the screen shows `The launcher stopped N times: see /boot/tvbench-diag`. Settings has a System row with uptime, boot count, previous boot, launcher restarts and the undervoltage flag. A black second with the setup screen returning is a launcher restart, the Raspberry Pi logo again is a reboot.

## Power

A Pi 5 needs the official 27 W USB C supply (5 V 5 A). On a weak supply the firmware lowers the ARM clock, from 2.4 GHz to as low as 1.0 GHz, and playback stutters. Every 2 seconds the app reads the `rpi_volt` hwmon `in0_lcrit_alarm` and the firmware `get_throttled` file when the kernel has one. The first time in a boot that either reports undervoltage or throttling, now or since boot, a toast says "The power supply is too weak: the box is slowing itself down. Use the official 27 W supply." Settings, System and updates, About has a Power supply row (Good, Too weak now, Was too weak this boot, Unknown) with how many of the last boots had a weak supply, from `power-boots.txt` in the diag dir (one line per boot, the last 50). After an unclean shutdown with undervoltage in the boot record, and no weak supply reported now, the toast says "The last start ended by a power drop. Try the official power supply." The notice only names the cause; the supply has to be changed.

Watchdog and reboots: the bcm2835 watchdog holds at most 15 s, so a longer `RuntimeWatchdogSec` is wrapped by the driver and resets the board every 30 to 40 s while systemd feeds it. `RuntimeWatchdogSec=15` only makes PID 1 ping the hardware watchdog. `tvbench.service` has `StartLimitBurst=5` in 60 s with no start limit action. The only deliberate reboot is `tvbench-markgood` after 90 s without a first frame on a trial boot.

`scripts/qemu-boot.sh` with `BOOT_APPEND=tvbench.proof=crash` runs a proof unit that exists only in the qemu image. `scripts/test-boot-units.sh` runs the scripts against fakes, and `crates/tv-app/tests/diag.rs` tests the panic file.

## SSH

The image runs dropbear (`tvbench-ssh.service`, port 22, independent of the launcher). Login is by public key only, as root. Password logins are off and the root password stays locked. Keys are never committed. Build with a file of public keys, one per line:

```
TVBENCH_SSH_KEYS=/path/to/keys.pub scripts/build-image.sh pi5
ssh root@tvbench journalctl -u tvbench -n 50
```

The keys land in `/root/.ssh/authorized_keys` on the read only root. With the variable unset nobody can log in. The host key is made on first start in `/data/tvbench/ssh/dropbear_ed25519_host_key`, so it survives reboots and updates. `scripts/check-ssh.sh` checks the build target.

Settings, System and updates, Remote access turns SSH off and on and shows the address, host key fingerprint and key count; `tvbench ssh status` prints the same. It is on until turned off. `TVBENCH_SSH=off` in `tvbench.env` on the boot partition wins over Settings. Turning it off keeps the keys.
