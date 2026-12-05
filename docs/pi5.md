# Pi 5 hardware check

Everything here needs a real Raspberry Pi 5 with a display. None of it was run on the desktop where the launcher was built, so every number and behaviour below is unverified until you run it.

## Install

```bash
cargo build --release -p tv-app --bin tvbench
sudo install -m 0755 target/release/tvbench /usr/bin/tvbench
sudo install -m 0644 dist/tvbench.service /etc/systemd/system/tvbench.service
sudo useradd --system --create-home --groups video,input,render,audio tvbench
sudo apt install cage mpv mesa-vulkan-drivers libvulkan1 vulkan-tools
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
mpv --hwdec=auto-safe --vo=gpu --gpu-context=wayland --fs /path/to/test_4k_hevc.mkv
mpv --hwdec=v4l2m2m-copy --vo=gpu --gpu-context=wayland --fs /path/to/test_1080p_h264.mkv
```

The launcher itself starts mpv with `--hwdec=auto-safe`. Check with `echo '{"command":["get_property","hwdec-current"]}' | socat - /tmp/tvbench-mpv-*/ipc.sock` while a video plays. It should not say `no`. Press Select to pause, left and right to seek, Back to return, and confirm the launcher comes back without a flash of the desktop.

## Remote control

HDMI CEC keys arrive as keyboard events. With `cec-client` or the kernel CEC input device, confirm the arrow keys, OK (Enter) and Back (Escape or Backspace) move focus. `evtest` on the CEC device shows what the remote sends.

## Idle and screensaver

Leave the box on Home for 5 minutes. The screensaver should start and one key press should wake it without moving focus. Playback must keep it awake.

## First boot setup and wifi

On a box with no `providers.toml` the launcher opens the setup screens instead of Home. With a network cable it goes straight to finding the server. Without one it scans for wifi through `NmcliNetwork` (`crates/tv-app/src/setup_net.rs`), which runs `nmcli` and needs NetworkManager on the image. This code was never run on a real network here, only its parsing and the setup flow against a fake `Network`. Check on the Pi:

```bash
nmcli --terse --fields SSID,SIGNAL,SECURITY device wifi list --rescan yes
sudo rm -f ~tvbench/.config/tvbench/providers.toml
sudo systemctl restart tvbench.service
```

Then pick a network with the remote, type the password with the on screen keyboard, and confirm the box joins it and shows the server list or the Quick Connect code. Ethernet is read from `/sys/class/net/eth*/carrier` and `en*`. `TVBENCH_SETUP_NETWORK=fake-wifi` or `fake-wired` and `TVBENCH_DISCOVERY_TARGET=host:port` replace the network and the broadcast target for development. `TVBENCH_SKIP_SETUP=1` opens Home with the demo library.

## What to report back

The V3DV driver line, the median frame times with the quality step they settled on, the `hwdec-current` value for a 4K HEVC file, and whether the key presses from the real remote work. File anything that fails as a new issue.
