# Pi 5 hardware check

Everything here needs a real Raspberry Pi 5 with a display. None of it was run on the desktop where the launcher was built, so every number and behaviour below is unverified until you run it.

## Install

```bash
cargo build --release -p tv-app --bin tvbench
sudo install -m 0755 target/release/tvbench /usr/bin/tvbench
sudo install -m 0644 dist/tvbench.service /etc/systemd/system/tvbench.service
sudo useradd --system --create-home --groups video,input,render,audio tvbench
sudo apt install cage gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav mesa-vulkan-drivers libvulkan1 vulkan-tools
sudo systemctl disable getty@tty1
sudo systemctl enable --now tvbench.service
```

## Vulkan on V3DV

```bash
vulkaninfo --summary | grep -E "deviceName|driverName"
```

Expect `V3D 7.1` and `V3DV Mesa`. If it lists llvmpipe, the V3DV driver is missing and the launcher is on software rendering.

## Frame times

```bash
sudo systemctl stop tvbench.service
sudo -u tvbench env XDG_RUNTIME_DIR=/run/user/$(id -u tvbench) TVBENCH_KIOSK=1 TVBENCH_STATS=1 \
  TVBENCH_QUALITY=auto cage -s -- /usr/bin/tvbench
```

The overlay under the clock shows milliseconds per frame, the quality step and the number of images loading. Walk Home, a row, Details and Library and write down the median at 1920x1080 and at 3840x2160 (set the mode with `wlr-randr` first). The budget is 16.6 ms. Then repeat with `TVBENCH_QUALITY=high` and `TVBENCH_QUALITY=low` and note where the auto ladder settles.

## Playback with hardware decode

```bash
gst-inspect-1.0 v4l2slh265dec
gst-launch-1.0 filesrc location=/path/to/test_4k_hevc.mkv ! matroskademux ! h265parse ! v4l2slh265dec ! fakesink
```

The launcher plays through lumina and GStreamer. Run it with `GST_DEBUG=2,v4l2codecs:4` and look for `v4l2slh265dec` in the log while a HEVC file plays. Press Select to pause, left and right to seek, Back to return, and confirm the launcher comes back without a flash of the desktop.

## Remote control

HDMI CEC keys arrive through the kernel: the vc4 HDMI driver exposes `/dev/cec0` and, with `CONFIG_MEDIA_CEC_RC`, an `rc-cec` input device. The launcher (kiosk mode, or `TVBENCH_EVDEV=1`) scans `/proc/bus/input/devices` every 3 seconds, opens each keyboard, USB remote, IR rc and CEC device under `/dev/input` and maps evdev codes to the same key events as the window (`tv_core::remote`, `tv_app::device_input`). A press seen from both the window and a device within 50 ms counts once. `tvbench-cec.service` runs the `tvbench-cec` binary (built from `crates/tv-app/src/bin/tvbench-cec.rs`, protocol in `tv_core::cec`). It never gives up: it watches `/dev/cec*` for both HDMI ports, re-reads the physical address from `cec-ctl` every 3 seconds (a TV that was off has none until it wakes), registers as a playback device, sends image view on, text view on and active source when the address appears and when the TV reports power on after standby, answers OSD name, vendor id, CEC version and power status queries, and keeps the last 20 messages. Keys reach the launcher through the kernel `rc-cec` input device. Settings, HDMI control (CEC) shows each adapter and sends a wake or claims the input on OK. The same text, with `journalctl -b -u tvbench-cec` and `dmesg | grep -i cec`, is written to `/boot/tvbench-diag/cec.txt` 15 s, 45 s and 135 s after boot and on demand, so it can be read by putting the SD card in a PC. Creating `/boot/tvbench-cec-standby` makes a CEC standby from the TV power the box off. `hdmi_force_hotplug` is not added: it belongs to the legacy firmware display stack and is ignored under `vc4-kms-v3d` (the KMS way is `video=HDMI-A-1:D` on the kernel command line, not needed here). Check with the TV remote that arrows, OK (Enter) and Back move focus, that the TV powers on and switches input at boot, and use `evtest` or `cec-ctl --monitor` to see what the remote sends. Back on the TV remote is CEC code 0x0d (Escape).

RC keys, from the kernel source (`cec-adap.c`, `cec-core.c`, the `rc-cec` keymap): a CEC keypress becomes an input event only if the adapter has `CEC_CAP_RC` and its logical addresses carry `CEC_LOG_ADDRS_FL_ALLOW_RC_PASSTHRU`, which `cec-ctl --playback` sets unless `--no-rc-passthrough` is given. The events are Linux key codes (KEY_OK 0x160, KEY_EXIT 174, KEY_ROOT_MENU 0x26a), not CEC codes, so `evdev_key` maps them. The launcher retries a node it could not open and rescans every 3 seconds, so a late `rc-cec` device is picked up (`tests/late_input.rs`). Keys only flow once `tvbench-cec` has configured a logical address. v4l-utils on the image is 1.32.0 (Buildroot `libv4l`), and the cec-ctl output formats in the parser tests come from its source.

`scripts/check-cec.sh` fails when the unit, its enable symlink, `/usr/bin/tvbench-cec` or `/usr/libexec/tvbench-boot-diag` is missing from the overlay or the built target. Boot partition diagnostics go through the shared `tvbench-boot-diag` helper: remount rw, copy, remount ro, and any failure goes to stderr and so to the journal.

## Idle and screensaver

Leave the box on Home for 5 minutes. The screensaver should start and one key press should wake it without moving focus. Playback must keep it awake.

## First boot setup and wifi

On a box with no `providers.toml` the launcher opens the setup screens instead of Home. The wired link is read live, not once: the setup view checks `/sys/class/net/eth*/carrier` and `en*` (fast path) and `nmcli device` for an `ethernet:connected` device (source of truth) every second while the Starting, WifiScanning and WifiList screens show, and a cable that appears moves the screen to finding the server (`Event::LinkChanged`). The Starting screen is held for `LINK_GRACE_SECS` (3.4 s) before wifi is offered. That number is the observed worst gap from launcher start to NetworkManager active in `docs/boot.md` (8.4 s minus 6.0 s) plus one poll; the real carrier up time on a Pi 5 is not measured yet. A cable that arrives later still wins, and a wifi attempt in progress is never interrupted. The onboard NIC is matched by the `eth` and `en` prefixes, so both `eth0` and the systemd name `end0` work (the interface actually seen is in the journal line `setup: wired link up`). Without a cable it scans for wifi through `NmcliNetwork` (`crates/tv-app/src/setup_net.rs`), which runs `nmcli` and needs NetworkManager on the image. Check on the Pi:

```bash
nmcli --terse --fields SSID,SIGNAL,SECURITY device wifi list --rescan yes
sudo rm -f ~tvbench/.config/tvbench/providers.toml
sudo systemctl restart tvbench.service
```

Then pick a network with the remote, type the password with the on screen keyboard, and confirm the box joins it and shows the server list or the Quick Connect code. Plug the cable in while the wifi list shows and the screen should move on by itself. `TVBENCH_SETUP_NETWORK=fake-wifi` or `fake-wired` and `TVBENCH_DISCOVERY_TARGET=host:port` replace the network and the broadcast target for development. `TVBENCH_SKIP_SETUP=1` opens Home with the demo library.

## What to report back

The V3DV driver line, the median frame times with the quality step they settled on, the `hwdec-current` value for a 4K HEVC file, and whether the key presses from the real remote work. File anything that fails as a new issue.
