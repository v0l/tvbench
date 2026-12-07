# Updates and recovery

This is the design for issue #1926 (plan S10) and the base for #1934 (S11, rollback proof). It says how a tvbench box takes an update without a way to brick it, and which parts are proven in software and which only on a Pi 5.

## Goals

- An update is a signed file. The box installs it into the slot it is not running from.
- The new slot gets one try. If the launcher does not draw a frame, the next boot is the old slot.
- Nothing the update does can change what the firmware boots by default until the new system has proven itself.
- No call home. The box looks for updates only when the user sets a URL (see the launcher section).

## Slot layout

One MBR disk, six partitions:

| Part | Name | Type | Size | Content |
|---|---|---|---|---|
| 1 | control | FAT16 | 8 MB | `autoboot.txt`, `tvbench-wifi.conf`, `tvbench.env`. Mounted at `/boot`, read only. No `config.txt`, so the firmware never treats it as a boot partition. It is the one partition Windows and macOS show, so the user edits it there. |
| 2 | boot A | FAT32 | 40 MB | firmware config, kernel `Image`, device trees, overlays |
| 3 | boot B | FAT32 | 40 MB | same, for slot B |
| 4 | extended | | | holds 5 to 7 |
| 5 | root A | squashfs, read only | 120 MB | the system for slot A |
| 6 | root B | squashfs, read only | 120 MB | the system for slot B |
| 7 | data | ext4 | 32 MB, grown to the card on first boot | credentials, posters, saved wifi, RAUC state. Never written by an update. |

The disk signature is `0x7b3c0bee`, so root A is `PARTUUID=7b3c0bee-05`, root B `-06`, data `-07`. A boot partition and a root partition are one slot: the firmware picks the boot partition and the kernel command line in it names the matching root. Kernel and modules always travel together, so they are tested together.

The image is 8 + 40 + 40 + 120 + 120 + 32 MB, about 360 MB, inside the 400 MB budget. Root B starts as a copy of root A, so a fresh card can boot either slot.

### What picks the root

Both boot partitions carry the same `config.txt`. It selects the command line by the partition the firmware booted from:

```
[boot_partition=2]
cmdline=cmdline-a.txt
[boot_partition=3]
cmdline=cmdline-b.txt
[all]
```

`cmdline-a.txt` has `root=PARTUUID=7b3c0bee-05`, `cmdline-b.txt` has `root=PARTUUID=7b3c0bee-06`. The same boot image can therefore be written to either slot and the root can never be paired with the wrong kernel. Without this conditional a bundle would have to patch `cmdline.txt` at install time with a hook, and a bundle built without the hook could leave both slots pointing at one root, which is how a box gets bricked.

## How the Pi firmware does A/B

The Pi 5 bootloader (in the SPI EEPROM) reads `autoboot.txt` from the first FAT partition before it looks for `config.txt`. Source: the Raspberry Pi documentation for `autoboot.txt` and the TRYBOOT section, and Bootlin, "Safe updates using RAUC on Raspberry Pi 5" (https://bootlin.com/blog/safe-updates-using-rauc-on-raspberry-pi-5/).

```
[all]
tryboot_a_b=1
boot_partition=2
[tryboot]
boot_partition=3
```

- `boot_partition=2` is the default: the firmware boots partition 2.
- `[tryboot]` applies only when the one shot tryboot flag is set. The flag is set from Linux with the VideoCore mailbox (`vcmailbox 0x00038064 4 0 1`, the same as `reboot "0 tryboot"` but without rebooting), or by `sudo reboot '0 tryboot'`. The firmware clears it at the next boot, and a power cycle clears it too.
- `tryboot_a_b=1` makes the tryboot choice a choice of partition. Without it the firmware loads `tryboot.txt` and `tryboot.img` instead of `config.txt`, which would need a file swap in each slot.
- The firmware tells the OS what it did in the device tree: `/chosen/bootloader/partition` (the boot partition number) and `/chosen/bootloader/tryboot` (1 when the flag was set). Both are 32 bit big endian integers, read with `fdtget /sys/firmware/fdt /chosen/bootloader partition`.
- Committing a trial is done by swapping the two `boot_partition` values in `autoboot.txt`. After the swap the proven slot is the default and the old one is the next trial target.

Versions: `[boot_partition=N]` in `config.txt` was added in rpi-eeprom release 2025-03-10 (Bootlin write up), so the Pi 5 needs an EEPROM from 2025-03-10 or later. `tryboot_a_b` is in the same generation of firmware. Check on the box with `vcgencmd bootloader_version`, update with `sudo rpi-eeprom-update -a` from Raspberry Pi OS or a stock card. The image does not update the EEPROM itself: an EEPROM update inside an A/B slot is a known way to make the firmware refuse to boot (rpi-eeprom issue 499), so it stays a one time manual step. The vcio driver that `vcmailbox` uses (`CONFIG_BCM_VCIO`) is in the Raspberry Pi kernel the image builds, not in mainline.

## What RAUC needs

RAUC (version 1.15.2 from Buildroot) has no Pi firmware backend. It has U-Boot, Barebox, GRUB, EFI and a `custom` backend that calls a program. We ship that program, `/usr/lib/rauc/backend/tvbench-boot`, a bash script. `system.conf`:

```
[system]
compatible=tvbench-pi5
bootloader=custom
data-directory=/data/rauc
mountprefix=/run/rauc/mnt
bundle-formats=-plain

[handlers]
bootloader-custom-backend=/usr/lib/rauc/backend/tvbench-boot

[keyring]
path=/etc/rauc/ca.pem

[slot.rootfs.0]
device=/dev/disk/by-partuuid/7b3c0bee-05
type=raw
bootname=A

[slot.boot.0]
device=/dev/disk/by-partuuid/7b3c0bee-02
type=raw
parent=rootfs.0

[slot.rootfs.1]
device=/dev/disk/by-partuuid/7b3c0bee-06
type=raw
bootname=B

[slot.boot.1]
device=/dev/disk/by-partuuid/7b3c0bee-03
type=raw
parent=rootfs.1
```

The two boot slots are children of the root slots, so RAUC treats a boot and root pair as one slot and installs both. The bundle format is `verity`, which needs `dm-verity` in the kernel (the image builds it in).

RAUC calls the backend with these commands, and the script answers on stdout:

| Command | Meaning | Script |
|---|---|---|
| `get-primary` | which slot boots by default | the slot of `boot_partition` in the `[all]` section of `autoboot.txt` |
| `set-primary SLOT` | boot SLOT next | if SLOT is not the default, set the tryboot flag with `vcmailbox`. If SLOT is the default and tryboot is active, commit by swapping `autoboot.txt`. |
| `get-state SLOT` | `good` or `bad` | `good` for the booted slot and for any slot while the tryboot flag is set, otherwise `bad` |
| `set-state SLOT good` | mark proven | if SLOT is not the default, commit: swap `autoboot.txt` |
| `set-state SLOT bad` | mark failed | nothing. The default is never moved to a slot that has not proven itself. |
| `get-current` | the slot running now | the slot of `/chosen/bootloader/partition` |

The firmware keeps no boot attempt counter, so a trial is one attempt: the same as a boot-attempts value of 1. `autoboot.txt` is rewritten by writing `autoboot.txt.new` on the control partition, `sync`, then `mv` over the old file. The control partition is mounted read only, so the script remounts it read write for those few lines and back.

The slot logic is also written once as a pure Rust state machine, `crates/tv-update`. Its tests drive it with a fake `autoboot.txt` and a fake clock, and a second test runs the real shell script against fake `fdtget` and `vcmailbox` and checks that it agrees with the Rust code in every state.

### Mark good

`tvbench-markgood.service` starts after `tvbench.service`. The launcher creates `/run/tvbench/first-frame` once it has presented its first frame (not when it starts, and not when the system is up). The service waits for that file, then runs `rauc status mark-good`, which calls `set-state` on the booted slot. If the file has not appeared after 90 seconds, a trial boot reboots at once and the firmware returns to the old slot, and a normal boot leaves the slot alone. `RuntimeWatchdogSec=20` makes systemd feed the Pi watchdog, so a hung system reboots by itself and a trial that hangs hard also ends on the old slot.

## Signing

- Bundles are signed with an X.509 key. The image trusts the certificate in `/etc/rauc/ca.pem`.
- The repository holds a throwaway development key and certificate in `keys/dev/` (`dev.key`, `dev.crt`). It exists so CI can build and verify a bundle. Anyone can sign with it, so an image built with it accepts anyone's update. It is for development images only, and its certificate subject says so.
- The production key is never in the repository. A release build sets `TVBENCH_RAUC_KEY` and `TVBENCH_RAUC_CERT` to files outside the tree (a CI secret written to a temp file, or a hardware token with a PKCS#11 URL in `TVBENCH_RAUC_KEY`). The image for release is built with `TVBENCH_RAUC_KEYRING` set to the production certificate, which is public and goes into `/etc/rauc/ca.pem`. A release image must not contain the development certificate.
- `scripts/build-bundle.sh` refuses the development key when `TVBENCH_RELEASE=1` is set.
- `buildroot/board/tvbench/post-build-pi5.sh` does the same for the image. With `TVBENCH_RELEASE=1` it fails when `TVBENCH_RAUC_KEYRING` is unset, and when the keyring is the development certificate. The check compares the SHA-256 of the DER form of the certificate, so a renamed copy or a re-encoded one is refused too. `scripts/build-image.sh` passes both variables to make. `crates/tv-update/tests/postbuild.rs` runs the script against a fake `TARGET_DIR` for the four cases.
- Which image the card holds today: any image built without `TVBENCH_RELEASE=1`, including `out/tvbench-pi5.img` from this issue, trusts the public development key, so anyone can sign a bundle it will install. Treat it as a development image. A release image must be built with `TVBENCH_RELEASE=1 TVBENCH_RAUC_KEYRING=/path/to/production.crt scripts/build-image.sh pi5`, and its bundles with `TVBENCH_RELEASE=1 TVBENCH_RAUC_KEY=... TVBENCH_RAUC_CERT=... scripts/build-bundle.sh pi5`.
- A device that holds only the production certificate rejects a bundle signed by the development key, and the other way round.

## Failure cases

The state machine tests (`crates/tv-update/tests/recovery.rs`) run each of these against the firmware model and assert which slot boots at the end.

| Failure | What happens | Where the old slot survives |
|---|---|---|
| New slot does not boot (kernel panic, no root, launcher never draws) | tryboot is one shot, so the next boot (watchdog, mark good timeout, or power cycle) uses the default | `autoboot.txt` is unchanged until mark good |
| Power loss while writing the new slot | the write targets only the inactive slot and the tryboot flag is set after the last write, so the default is still the old slot | the other slot is never written, `autoboot.txt` is not touched |
| Power loss while committing | `autoboot.txt.new` is written then renamed, so the firmware sees either the old file or the new one, never half of one | both outcomes boot a slot that has booted |
| Bundle corrupt | the verity bundle fails a hash check while it streams, RAUC stops with an error, the tryboot flag is never set | the default is unchanged, the half written slot is not booted |
| Bundle signed by the wrong key | RAUC checks the manifest signature against the keyring before it writes anything | nothing is written |
| Launcher crash loops in the new slot | no first frame, so mark good never runs and the trial ends as the first failure case | same |

Not covered by software: the default slot itself going bad after it has been committed (a damaged card). The Pi firmware has no fallback for that. The recovery is to reflash the card (`tvbench-flash`), and the data partition is separate so a user can copy it first.

## Launcher update checker

The launcher never contacts anything by itself. The config file `/data/tvbench/config/update.toml` (or `update.toml` in `TVBENCH_CONFIG_DIR`) has an optional `url`. With no URL the Settings row shows "Updates: Off" and no request is made. With a URL, choosing the row fetches a small JSON file, compares its `version` to the running one with a pure function, and shows "Up to date", "Update available: X" or the error. It does not download or install a bundle. Installing is `rauc install URL` from a shell or the next issue's flow. No identifier is sent, only a plain GET with the user agent `tvbench`.

```toml
url = "https://example.org/tvbench/latest.json"
```

```json
{ "version": "0.2.0", "bundle": "https://example.org/tvbench/tvbench-0.2.0.raucb" }
```

## Hardware steps for the user

These cannot be run in software, and have not been run. The Pi 5 needs the EEPROM from 2025-03-10 or later.

1. Build the image with `scripts/build-image.sh pi5` and flash `out/tvbench-pi5.img` with `tvbench-flash` or `dd`.
2. Boot, then on the box (ssh or a console): `rauc status`. Expect booted slot A, both slots listed. Check `cat /boot/autoboot.txt` shows `boot_partition=2` and `[tryboot]` `boot_partition=3`.
3. Build a bundle on the desktop: `scripts/build-bundle.sh pi5` writes `out/tvbench-pi5.raucb`. Copy it to `/data/` with `scp`.
4. Install: `rauc install /data/tvbench-pi5.raucb`, then `reboot`.
5. Expect the box to come up in slot B (`rauc status` shows booted B, `cat /boot/autoboot.txt` has `boot_partition=3` once `tvbench-markgood` has run, about a second after the home screen).
6. Pull power during step 4: start the install, and unplug the Pi while `rauc install` is still writing. Power on again. Expect slot A, `rauc status` slot B marked bad, and a second `rauc install` to succeed.
7. Break the trial. Build the three broken bundles the way the tests do (`crates/tv-update/tests/rollback.rs`): one whose launcher exits at start, one whose launcher hangs before the first frame, and one that draws but is signed by another key. Install the first, then `reboot`.
   - Expect a black screen for about 90 seconds after the reboot into slot B, then a second reboot, and slot A back on the home screen. About 2 to 3 minutes in total from `reboot`.
   - `rauc status` then shows `booted: rootfs.0` (slot A), `boot status: good` for A, and `boot status: bad` for B. `cat /boot/autoboot.txt` still has `boot_partition=2` under `[all]`. Running `reboot` again stays on A, B is never retried.
   - On the serial console (the Pi 5 debug UART, 115200 baud) or `journalctl -b -1 -u tvbench-markgood`, look for `no first frame after 90s on a trial boot, rebooting to the old slot`. On the next boot `journalctl -b -u tvbench-markgood` shows no such line.
   - The hung bundle ends the same way. If the whole system hangs the 20 second watchdog reboots it, which is also back on A.
8. Wrong key: install the third bundle with `rauc install`. Expect `signature verification failed` and no change in `rauc status`.

### What was proven without a Pi

- `crates/tv-update/tests/rollback.rs` builds all three broken bundles with `scripts/build-bundle.sh` and the dev key (the third with a throwaway key), checks with `rauc info` which keyring accepts each, and drives the simulator through install, trial boot, no first frame, the 90 second timeout, return to slot A, slot A good, slot B bad and not retried over three more boots.
- `crates/tv-update/tests/markgood.rs` runs the real `tvbench-markgood` script with fake `rauc`, `systemctl` and `fdtget`: it does nothing until the frame file exists, then calls `rauc status mark-good` once, and on a trial with no frame calls `systemctl reboot` after the timeout.
- `crates/tv-app/tests/updates.rs` checks the launcher writes the frame file only after a rendered and presented frame, not after a failed render, not when the window cannot start, and removes a stale file at start.
- qemu was not used. The qemu image has no Pi firmware, so no `tryboot`, no `autoboot.txt` and no slot switch, and its overlay does not carry `tvbench-markgood`, the rauc backend or a second root. A qemu boot could only show the launcher reaching a first frame, which `docs/image.md` already records. The timeout and reboot logic is the same script the Pi runs and is covered above.
