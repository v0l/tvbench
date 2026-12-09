# Image

`out/tvbench-pi5.img` is a flashable Raspberry Pi 5 image built with Buildroot from the external tree in `buildroot/`. What has been run on it is in [status.md](status.md).

## Build

```bash
scripts/build-image.sh pi5
```

The script downloads Buildroot and runs make under `systemd-run --user` with `MemoryMax=16G`, `nice -n 19` and `BR2_JLEVEL=8`. Output goes to `/mnt/data/cargo-target/tvbench-buildroot/output-pi5` and sources to `/mnt/data/tvbench-dl`. Override with `TVBENCH_BUILD_DIR`, `BR2_DL_DIR`, `BR2_JLEVEL` and `TVBENCH_MEMORY_MAX`.

The launcher is the `tvbench` package in `buildroot/package/tvbench`. It rsyncs this repository, vendors crates with `cargo vendor --locked` and cross builds `tv-app` for aarch64 (release, thin LTO). The first build takes hours, a rebuild after a launcher change takes minutes.

`scripts/build-image.sh qemu` builds the same userland for a qemu `virt` machine with llvmpipe and lavapipe in place of V3D. `scripts/qemu-boot.sh` boots it headless and writes the serial console to `out/qemu/serial.log` and a screen dump to `out/qemu/screen.ppm`. `BOOT_ENV="TVBENCH_SKIP_SETUP=1 ..."` replaces `tvbench.env` for that run.

`TVBENCH_SSH_KEYS=/path/to/keys.pub` adds public keys for root login, see [boot.md](boot.md).

## Layout

| Partition | Type | Content |
|---|---|---|
| 1 control, 8 MB | FAT16 | `autoboot.txt`, optional `tvbench-wifi.conf` and `tvbench.env`. Mounted at `/boot` |
| 2 boot A, 40 MB | FAT32 | firmware config, kernel `Image`, device trees, `config.txt`, `cmdline-a.txt`, `cmdline-b.txt` |
| 3 boot B, 40 MB | FAT32 | same as boot A |
| 5 root A, 120 MB | squashfs (xz), read only | the whole system |
| 6 root B, 120 MB | squashfs (xz), read only | a copy of root A on a fresh card |
| 7 data, 32 MB, grown to the card on first boot | ext4 | credentials, poster cache, saved wifi, RAUC state |

Partition 4 is the MBR extended partition that holds 5 to 7. Slot design, RAUC and signing are in [updates.md](updates.md).

Partitions are found by `PARTUUID=7b3c0bee-NN`. The root is read only and `/var` is a tmpfs. The launcher writes only under `/data/tvbench` (`config/` with `providers.toml` and `credentials.json`, `cache/` for posters). `tvbench-growdata.service` grows partition 7 and its filesystem to the end of the card after boot.

## Size budget

The image is 360 MiB against a budget of 400 MB (419430400 bytes). The squashfs root is 102 MiB in a 120 MiB slot, and the signed bundle is 113 MiB. Check the size after every build, and do not let it pass the budget.

## Player stack

The launcher plays video with `lumina-video-core` ([player.md](player.md)) on GStreamer 1.24. There is no mpv in the image. What lumina asks for at run time: `uridecodebin3` and `playbin3`, `queue2`, `videoconvert` to an `appsink` with NV12 caps (DMABuf memory when the decoder offers it), `audioconvert`, `audioresample`, `volume` and `alsasink`.

| Package | Plugins | Why |
|---|---|---|
| gstreamer1 | core, coreelements, typefind | pipeline and base classes |
| gst1-plugins-base | app, playback, typefind, audioconvert, audioresample, volume, videoconvertscale, alsa, opus, ogg, vorbis | the elements above and ALSA output |
| gst1-plugins-good | isomp4, matroska, audioparsers, autodetect, id3demux, souphttpsrc, avi, wavparse | mp4 and mkv demuxers, parsers, http streams from Jellyfin |
| gst1-plugins-bad | v4l2codecs, videoparsersbad, mpegtsdemux, hls, waylandsink | `v4l2slh265dec` for the Pi 5 HEVC block, parsers, mpeg ts, HLS |
| gst1-libav and ffmpeg | h264, hevc, mpeg2video, mpeg4, vp9, vc1, aac, ac3, eac3, mp3, mp2, flac, dca, truehd, pcm decoders only | software decode for what has no V4L2 decoder |
| glib-networking, libsoup3 | gio TLS, http client | https streams |
| libgudev, opus, xkeyboard-config | | v4l2codecs, the opus plugin, and cage keymaps (without them no key reaches the launcher) |

No GPL plugin is installed. The image stays LGPL as long as `BR2_PACKAGE_FFMPEG_GPL` and `BR2_PACKAGE_FFMPEG_NONFREE` stay off. The qemu kernel also gets virtio sound so the audio sink has a device.

## Kernel modules

All modules must be plain `.ko`: the image kmod has no xz support and the kernel no `CONFIG_MODULE_DECOMPRESS`, so `.ko.xz` modules would leave vc4 and v3d unloaded and cage with no `/dev/dri/card0`. `linux.fragment` sets `# CONFIG_MODULE_COMPRESS is not set`. `scripts/check-modules.sh` runs in `build-image.sh pi5` and fails on a compressed module, a plain module that is not an ELF or that modinfo cannot read, a `modules.dep` entry for a missing file, or a missing vc4, v3d or drm_dma_helper.

`tvbench-display-check.service` waits until 15 s of uptime and, if no `/dev/dri/card*` exists, prints one line on tty1, the journal and kmsg with the `modprobe -v vc4` result and the last vc4, v3d and drm dmesg lines. It never reboots. `scripts/test-boot-units.sh` (the CI job `image-checks`) checks the cmdline files and runs the display check against fakes, and fails if any unit gets a reboot failure action.

## Direct display image changes

The launcher can present without a compositor (see the decision record in [hdr.md](hdr.md)). Cage stays the default. Direct display is opt in and never changes a boot unless asked.

1. `tvbench.service` starts `/usr/libexec/tvbench-start`. The script reads `TVBENCH_DISPLAY` (from `/boot/tvbench.env`, which the unit already reads). Unset or `cage` runs `cage -s -- /usr/bin/tvbench` exactly as before. `direct` runs `/usr/bin/tvbench` with the same variable, and the launcher takes the direct path in `direct_run.rs` (seat, udev hotplug, connector commit, offscreen render, scanout, first frame file). A direct process that exits non zero before its first frame hands the same start to cage at once, so a scanout failure never leaves a blank box.
2. Each direct start adds one to `/data/tvbench/diag/direct-failures`, and removes the old first frame marker. A first frame resets it to 0, also when the process dies later, so a crash after a frame (a transient) never counts toward the cage fallback and the unit restarts into direct again. Only starts that never reach a first frame count: after 2 in a row, `tvbench-start` runs cage instead and says why in the journal. Delete the counter file to try direct again.
3. The launcher is built with `--features direct-drm` (`tvbench.mk`), so one image holds both paths. Cage and seatd stay installed.
4. `libseat.rs`, `uevent.rs`, `drm_device.rs`, `display_card.rs`, `kms_scanout.rs`, `dmabuf.rs` and `direct_run.rs` hold the code, tested against fakes and lavapipe. How a frame reaches the TV is in [display.md](display.md).
5. `usr/lib/udev/rules.d/71-tvbench-seat.rules` tags the card for the seat and sets render and input groups.
6. `scripts/test-boot-units.sh` runs `tvbench-start` with fake commands: unset and `cage` run cage, `direct` runs direct, the third failed start falls back to cage, a first frame clears the counter.

What changed without cage on the direct path: the first frame marker `/run/tvbench/first-frame` is written by `FirstFrame::note_presented` after the first frame is presented on the display, so `tvbench-markgood`, `tvbench-timeline` and `tvbench-boot-record` work unchanged. `tvbench-hdmi-link` reads kernel debugfs and needs no compositor, so `/run/tvbench/hdmi-state` keeps working. Input is read from the evdev devices directly, as before.

A blind box is not possible from this path: `direct_run::run` logs `direct display failed at <stage>: <reason>` and exits non zero when the seat, the card, the connector, the acquire check or the surface fails, so `Restart=always`, `OnFailure=tvbench-launcher-failed.service` and the failure counter see it, and `tvbench-start` returns to cage after 2 starts. A build without `direct-drm` exits non zero the same way. If cage is later removed from the image, that fallback goes with it, and recovery is ssh and the A/B slot (the other slot boots the previous image, see [updates.md](updates.md)). Do not remove cage before every check below passes.

On box checks, in order. All of this is NOT VERIFIED ON HARDWARE.

Recovery when the direct path shows nothing. Over ssh: `sed -i '/^TVBENCH_DISPLAY=/d' /boot/tvbench.env && systemctl restart tvbench` returns to cage, and `echo 2 > /data/tvbench/diag/direct-failures` makes the next start use cage even with the variable set. Without ssh: mount the FAT boot partition on a laptop and delete the `TVBENCH_DISPLAY=direct` line from `tvbench.env`. While cage is not installed, recovery is the other A/B slot.

1. Way back to cage first. On a laptop, mount the FAT boot partition and delete the `TVBENCH_DISPLAY=direct` line from `tvbench.env`. Or over ssh: `sed -i '/^TVBENCH_DISPLAY=/d' /boot/tvbench.env && systemctl restart tvbench`. Then `journalctl -u tvbench -b | grep tvbench-start` must say `display cage`.
2. Safe seat checks, with the launcher stopped (`systemctl stop tvbench`): `systemctl status seatd`, `ls -l /run/seatd.sock`, `id tvbench`, `ls -l /usr/lib/libseat.so.1`.
3. Opt in: add `TVBENCH_DISPLAY=direct` to `/boot/tvbench.env`, then `systemctl restart tvbench`. The journal must say `display direct, start 1 of 2`, and `ls /run/tvbench/first-frame` must exist within a minute.
4. Look at the TV: the home screen must show with no cursor. `cat /data/tvbench/diag/direct-failures` must read 0.
5. `cat /run/tvbench/hdmi-state` and `modetest -M vc4 -c | grep -A3 -E 'Colorspace|HDR_OUTPUT_METADATA'`: the connector is active at the TV mode.
6. Play `hdr10.mp4` and read the TV info screen: it must show HDR10. `max bpc` reads 10 in the state file.
7. Unplug and replug the HDMI cable: the picture must come back within a few seconds.
8. Switch VT with ctrl alt F2 and back: the picture must resume.
9. Report each result so it is recorded in `docs/status.md`.

## Wifi and network

Ethernet gets an address from NetworkManager's DHCP. For wifi, put `tvbench-wifi.conf` on the boot partition (the FAT partition, readable from any computer):

```
ssid=My Network
psk=my password
country=IE
```

`tvbench-wifi.service` runs only when that file exists, creates a NetworkManager connection and brings it up. First boot setup also scans and joins wifi with the remote and on screen keyboard through `nmcli`. Saved connections live on the data partition.

Extra launcher environment variables go in `tvbench.env` on the boot partition, one `NAME=value` per line.

First boot setup reads the wired link live: `/sys/class/net/eth*/carrier` and `en*` as the fast path and `nmcli device` as the source of truth, every second while the Starting, WifiScanning and WifiList screens show. A cable that appears moves the screen on (`Event::LinkChanged`). The Starting screen is held for `LINK_GRACE_SECS` (3.4 s) before wifi is offered, so a cable still negotiating is not taken for no cable. The launcher logs `setup: wired link up N.N s after launcher start`. `TVBENCH_SETUP_NETWORK=fake-wifi` or `fake-wired` and `TVBENCH_DISCOVERY_TARGET=host:port` replace the network and the broadcast target for development, and `TVBENCH_SKIP_SETUP=1` opens Home with the demo library.

## Remote control and CEC

The vc4 HDMI driver exposes `/dev/cec0` and, with `CONFIG_MEDIA_CEC_RC`, an `rc-cec` input device. The launcher (kiosk mode or `TVBENCH_EVDEV=1`) maps evdev codes from keyboards, USB remotes, IR and CEC to the same keys as the window.

`tvbench-cec.service` runs the `tvbench-cec` binary (`crates/tv-app/src/bin/tvbench-cec.rs`, protocol in `tv_core::cec`). It never gives up: it watches `/dev/cec*` for both HDMI ports, re-reads the physical address from `cec-ctl` every 3 s, registers as a playback device, sends image view on, text view on and active source when the address appears and when the TV leaves standby, and answers OSD name, vendor id, CEC version and power status queries. Keys reach the launcher through `rc-cec`, only once a logical address is configured, and only when the adapter has `CEC_CAP_RC` and passthrough (`cec-ctl --playback` sets it). The events are Linux key codes (KEY_OK, KEY_EXIT, KEY_ROOT_MENU), mapped by `evdev_key`.

Settings, HDMI control (CEC) shows each adapter and sends a wake or claims the input on OK. The same text plus `journalctl -b -u tvbench-cec` and `dmesg | grep -i cec` is written to `/boot/tvbench-diag/cec.txt` 15 s, 45 s and 135 s after boot. Creating `/boot/tvbench-cec-standby` makes a CEC standby from the TV power the box off. `hdmi_force_hotplug` is not used, it is ignored under `vc4-kms-v3d`. `scripts/check-cec.sh` fails when the unit, its enable symlink, `/usr/bin/tvbench-cec` or the boot diag helper is missing from the overlay or the built target.

## Flash

`scripts/flash.sh /dev/sdX` writes `out/tvbench-pi5.img` (`TVBENCH_IMAGE` names another file). With no arguments it lists the devices it would accept. The writer (`crates/tvbench-flash`) refuses system disks, NVMe, ZFS, RAID and anything too large, needs the device name typed again, and verifies by reading back.

By hand, checking the device name twice because this erases it:

```bash
lsblk
sudo dd if=out/tvbench-pi5.img of=/dev/sdX bs=4M conv=fsync status=progress
sync
```

`tvbench_usb::ui::Maker` in `crates/tvbench-usb` is the same writer as an egui_bench panel for the bench-suite launcher: pick the latest release (downloaded, optionally checked against a sha256) or an image file, choose a removable device, confirm in a modal, then write and verify. Not root, it runs `tvbench-flash write IMAGE DEVICE --yes-device DEVICE` through `pkexec` and reads its progress. A 404 on the release url shows "no release published yet" and leaves no file. `TOOL_ID`, `TOOL_TITLE` and `TOOL_SUMMARY` in the crate are what a launcher registry entry needs.

## What to read on a Pi

```bash
vulkaninfo --summary | grep -E "deviceName|driverName"
journalctl -u tvbench -b
journalctl -b -o short-monotonic -u tvbench-timeline
```

The Vulkan line should say `V3D 7.1` and `V3DV Mesa`. If it names llvmpipe the box is on software rendering. The Pi image has no software Vulkan fallback, so a V3D failure shows as a black screen. For frame times run the launcher with `TVBENCH_STATS=1`, walk Home, a row and Details at 1920x1080 and 3840x2160, and compare `TVBENCH_QUALITY=high`, `medium` and `low` against `auto`. The budget is 16.6 ms.

Idle: leave the box on Home for 5 minutes. The screensaver should start and one key press wakes it without moving focus. Playback keeps it awake.

Record what you find in [status.md](status.md) and file failures as issues.
