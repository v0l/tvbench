# Updates and recovery

How a box takes an update without a way to brick it. What has been run on a real Pi is in [status.md](status.md).

- An update is a signed file. The box installs it into the slot it is not running from.
- The new slot gets one try. If the launcher does not draw a frame, the next boot is the old slot.
- Nothing the update does can change what the firmware boots by default until the new system has proven itself.
- No call home. The box looks for updates only when you set a URL.

## Slots

One MBR disk. The partition table is in [image.md](image.md). A boot partition and a root partition are one slot: the firmware picks the boot partition and its kernel command line names the matching root, so kernel and modules always travel together. The data partition is never written by an update. Root B starts as a copy of root A, so a fresh card boots either slot.

The disk signature is `0x7b3c0bee`: root A is `PARTUUID=7b3c0bee-05`, root B `-06`, data `-07`. Both boot partitions carry the same `config.txt`, which picks the command line by the partition the firmware booted from:

```
[boot_partition=2]
cmdline=cmdline-a.txt
[boot_partition=3]
cmdline=cmdline-b.txt
[all]
```

So one boot image can be written to either slot and a root can never be paired with the wrong kernel.

## Tryboot

The Pi 5 bootloader reads `autoboot.txt` from the first FAT partition (the control partition, which has no `config.txt`):

```
[all]
tryboot_a_b=1
boot_partition=2
[tryboot]
boot_partition=3
```

- `boot_partition=2` is the default.
- `[tryboot]` applies only when the one shot tryboot flag is set, from Linux with `vcmailbox 0x00038064 4 0 1` or `reboot '0 tryboot'`. The firmware clears it at the next boot, and a power cycle clears it too.
- `tryboot_a_b=1` makes the tryboot choice a partition choice. Without it the firmware loads `tryboot.txt` instead of `config.txt`.
- The firmware reports what it did in the device tree: `/chosen/bootloader/partition` and `/chosen/bootloader/tryboot`, big endian integers read with `fdtget /sys/firmware/fdt /chosen/bootloader partition`.
- Committing a trial swaps the two `boot_partition` values in `autoboot.txt`.

`[boot_partition=N]` in `config.txt` needs rpi-eeprom 2025-03-10 or later. Check with `vcgencmd bootloader_version`, update with `sudo rpi-eeprom-update -a` from a stock card. The image never updates the EEPROM: doing it inside an A/B slot is a known way to make the firmware refuse to boot. The vcio driver behind `vcmailbox` is in the Raspberry Pi kernel, not mainline.

## RAUC

RAUC 1.15.2 has no Pi backend, so the image ships `/usr/lib/rauc/backend/tvbench-boot`, a bash script, as the `custom` backend. `system.conf`:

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
```

Slot B is the same with partitions 06 and 03. The boot slots are children of the root slots, so a boot and root pair installs as one. Bundles are `verity`, which needs `dm-verity` in the kernel.

| Command | Script answers |
|---|---|
| `get-primary` | the slot of `boot_partition` in the `[all]` section of `autoboot.txt` |
| `set-primary SLOT` | if SLOT is not the default, set the tryboot flag. If it is the default and tryboot is active, commit by swapping `autoboot.txt` |
| `get-state SLOT` | `good` for the booted slot and for any slot while tryboot is set, otherwise `bad` |
| `set-state SLOT good` | if SLOT is not the default, commit |
| `set-state SLOT bad` | nothing, the default never moves to an unproven slot |
| `get-current` | the slot of `/chosen/bootloader/partition` |

The firmware keeps no attempt counter, so a trial is one attempt. `autoboot.txt` is rewritten as `autoboot.txt.new`, then `sync`, then `mv`. The control partition is read only and the script remounts it read write for those lines.

The same logic is a pure Rust state machine in `crates/tv-update`. Its tests drive it with a fake `autoboot.txt` and a fake clock, and one test runs the real script against fake `fdtget` and `vcmailbox` and checks it agrees in every state.

## Mark good

`tvbench-markgood.service` starts after `tvbench.service`. The launcher creates `/run/tvbench/first-frame` once it has presented its first frame. The service waits for that file, then runs `rauc status mark-good`, which calls `set-state` on the booted slot. If the file has not appeared after 90 seconds, a trial boot reboots at once and the firmware returns to the old slot, and a normal boot leaves the slot alone. `RuntimeWatchdogSec=15` makes systemd feed the Pi watchdog, so a hung system reboots and a trial that hangs also ends on the old slot. `tvbench.service` has `StartLimitBurst=5` in 60 s with no reboot action, so a looping launcher ends up failed and shows its error on tty1.

## Signing

- Bundles are signed with an X.509 key. The image trusts the certificate in `/etc/rauc/ca.pem`.
- `keys/dev/` holds a throwaway development key and certificate so CI can build and verify a bundle. Anyone can sign with it, so an image built with it accepts anyone's update. Development images only.
- The production key is never in the repository. A release build sets `TVBENCH_RAUC_KEY` and `TVBENCH_RAUC_CERT` to files outside the tree (a CI secret in a temp file, or a PKCS#11 URL). The release image is built with `TVBENCH_RAUC_KEYRING` set to the production certificate, and must not contain the development one.
- The release key rule: `scripts/build-bundle.sh` refuses the development key when `TVBENCH_RELEASE=1`. `buildroot/board/tvbench/post-build-pi5.sh` fails with `TVBENCH_RELEASE=1` when `TVBENCH_RAUC_KEYRING` is unset or is the development certificate, compared by the SHA-256 of the DER form so a renamed or re-encoded copy is refused. `crates/tv-update/tests/postbuild.rs` runs it against a fake `TARGET_DIR`.
- Any image built without `TVBENCH_RELEASE=1` trusts the public development key. Treat it as a development image.

```bash
TVBENCH_RELEASE=1 TVBENCH_RAUC_KEYRING=/path/to/production.crt scripts/build-image.sh pi5
TVBENCH_RELEASE=1 TVBENCH_RAUC_KEY=... TVBENCH_RAUC_CERT=... scripts/build-bundle.sh pi5
```

A device with only the production certificate rejects a bundle signed by the development key, and the reverse.

## Failure cases

`crates/tv-update/tests/recovery.rs` runs each against the firmware model and asserts which slot boots.

| Failure | What happens |
|---|---|
| New slot does not boot, or the launcher never draws | tryboot is one shot, so the next boot (watchdog, mark good timeout or power cycle) uses the default. `autoboot.txt` is unchanged until mark good |
| Power loss while writing | only the inactive slot is written and the tryboot flag is set after the last write, so the default is still the old slot |
| Power loss while committing | the file is written then renamed, so the firmware sees the old file or the new one, never half |
| Corrupt bundle | the verity hash check fails while streaming, RAUC stops and the flag is never set |
| Wrong signing key | RAUC checks the manifest signature before it writes anything |
| Launcher crash loop in the new slot | no first frame, so mark good never runs and the trial ends as in the first row |

Not covered: the default slot going bad after a commit (a damaged card). The firmware has no fallback for that. Reflash with `tvbench-flash`, after copying the data partition if you need it.

## Build and install a bundle

1. Build the image with `scripts/build-image.sh pi5` and flash it ([image.md](image.md)).
2. On the box, `rauc status` shows booted slot A and both slots. `cat /boot/autoboot.txt` shows `boot_partition=2` and `[tryboot]` `boot_partition=3`.
3. On the desktop, `scripts/build-bundle.sh pi5` writes `out/tvbench-pi5.raucb`. Copy it to `/data/`.
4. `rauc install /data/tvbench-pi5.raucb`, then `reboot`.
5. The box comes up in slot B. `rauc status` shows booted B, and `/boot/autoboot.txt` has `boot_partition=3` once `tvbench-markgood` has run, about a second after the home screen.

To prove rollback, build the three broken bundles the way `crates/tv-update/tests/rollback.rs` does (a launcher that exits at start, one that hangs before the first frame, one signed by another key) and install the first. Expect a black screen for about 90 seconds, a second reboot and slot A back, 2 to 3 minutes in all. `rauc status` then shows A good and B bad, `autoboot.txt` still has `boot_partition=2`, and B is never retried. The serial console (debug UART, 115200 baud) or `journalctl -b -1 -u tvbench-markgood` shows `no first frame after 90s on a trial boot, rebooting to the old slot`. The wrong key bundle gives `signature verification failed` and no change in `rauc status`. Pulling power during `rauc install` leaves slot A booting and a second install succeeds.

## Update checker

The launcher never contacts anything by itself. `update.toml` in the config directory has an optional `url`. With none, Settings shows "Updates: Off" and no request is made. With one, choosing the row fetches a small JSON file, compares its `version` to the running one and shows "Up to date", "Update available: X" or the error. It does not download or install. Install with `rauc install URL` from a shell. Only a plain GET with the user agent `tvbench` is sent.

```toml
url = "https://example.org/tvbench/latest.json"
```

```json
{ "version": "0.2.0", "bundle": "https://example.org/tvbench/tvbench-0.2.0.raucb" }
```

## Updates from Settings on the Debian image

The Debian image updates with apt, not slots, and everything on this page is OS management that compiles only with the `os` feature ([os-feature.md](os-feature.md)). A build without it shows the single Updates row for the app itself. The webOS app self update stays behind the `webos` feature. Settings has these rows after Updates, shown only when `/var/lib/tvbench/apt-request` exists:

| Row | What it does |
|---|---|
| Check for updates | runs `apt-get update` and lists what would change. Shows when it last ran and how many packages are waiting |
| Install updates | the first press asks for confirmation and lists the packages with old and new versions, the second press runs `apt-get -y upgrade` |
| Restart to finish | only shown when `/var/run/reboot-required` exists, reboots the box |
| Install security updates automatically | off by default, writes `/etc/apt/apt.conf.d/52tvbench-security-only` so `unattended-upgrades` takes only the Debian security origin, never reboots and never removes |
| Last update result | state, exit code and a plain error text |

Nothing updates unless you press a button or switch the automatic security option on. The only network traffic is apt talking to the sources in `/etc/apt`.

### The helper

The launcher runs as the user `tvbench` and cannot run apt. It writes one line to `/var/lib/tvbench/apt-request/request`. `tvbench-apt-helper.path` sees the file and starts `tvbench-apt-helper.service`, which runs `/usr/libexec/tvbench-apt-helper` as root. The helper refuses to run as any other user, reads the file without following links, deletes it, and accepts only these lines, each ending in a newline and at most 32 bytes:

```
check
upgrade
reboot
security-on
security-off
```

Anything else is refused, logged to the journal and shown as Refused. The only commands it ever runs are `apt-get -q update`, `apt-get -q -s upgrade`, `apt-get -y -q upgrade` (with `Dpkg::Options::=--force-confold` and `APT::Keep-Downloaded-Packages=true`), `dpkg-query -W` for versions, and `systemctl reboot` when the reboot marker exists. Never `dist-upgrade`, never remove, never install a new package.

### Status file

`/var/lib/tvbench-updates/status.json`, written by the helper and read by the launcher: `state` (`idle`, `running`, `done`, `failed`, `refused`), `action`, `last_check`, `upgradable` (name, from, to), `before` and `after` versions, `reboot_required`, `security_auto`, `exit_code`, `error` and the last 12 lines of the apt output in `log`.

### Recovery and pinning

`/etc/apt/apt.conf.d/51tvbench-keep-debs` keeps downloaded packages and nothing runs `apt-get clean`, so old versions stay in `/var/cache/apt/archives`. Go back over ssh:

```bash
ls /var/cache/apt/archives | grep libfoo
sudo apt install libfoo=1.0-1
```

Pin a version so upgrade leaves it alone:

```bash
sudo apt-mark hold libfoo
sudo apt-mark unhold libfoo
```

## Tests

- `crates/tvbench-apt-helper/tests` covers the request grammar and a table of refused lines, the helper against a fake `apt-get` on PATH that records its arguments, the status file read back and the refusal to run as a non root user. `crates/tv-app/tests/os_updates.rs` covers the rows with a fake status file and their layout at the eight sizes, 1278x1390 and 390 wide.
- `tests/rollback.rs` builds the three broken bundles with `scripts/build-bundle.sh`, checks with `rauc info` which keyring accepts each, and drives the simulator through install, trial boot, the 90 second timeout, return to A, A good, B bad and not retried.
- `tests/markgood.rs` runs the real `tvbench-markgood` script with fake `rauc`, `systemctl` and `fdtget`.
- `crates/tv-app/tests/updates.rs` checks the launcher writes the frame file only after a presented frame, not after a failed render, and removes a stale file at start.
- qemu has no Pi firmware, so it cannot show tryboot or a slot switch.
