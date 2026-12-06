# tvbench image

`out/tvbench-pi5.img` is a flashable Raspberry Pi 5 image built with Buildroot 2026.11 from the external tree in `buildroot/`.

## Build

```bash
scripts/build-image.sh pi5
```

The script downloads Buildroot, then runs make under `systemd-run --user` with `MemoryMax=16G`, `nice -n 19` and `BR2_JLEVEL=8`. Output goes to `/mnt/data/cargo-target/tvbench-buildroot/output-pi5` and the sources to `/mnt/data/tvbench-dl`. Override with `TVBENCH_BUILD_DIR`, `BR2_DL_DIR`, `BR2_JLEVEL` and `TVBENCH_MEMORY_MAX`.

The launcher is the `tvbench` package in `buildroot/package/tvbench`. It rsyncs this repository, vendors the crates with `cargo vendor --locked` and cross builds `tv-app` for aarch64 with the release profile (thin LTO). The first build took about 3 hours of wall time on a busy 48 core host with 8 jobs (host rustc, the Raspberry Pi kernel and mesa dominate). A rebuild after a launcher change takes minutes.

`scripts/build-image.sh qemu` builds the same userland for a qemu `virt` machine with llvmpipe and lavapipe in place of V3D. `scripts/qemu-boot.sh` boots it headless, writes the serial console to `out/qemu/serial.log` and a screen dump to `out/qemu/screen.ppm`. `BOOT_ENV="TVBENCH_SKIP_SETUP=1 ..."` replaces `tvbench.env` on the boot partition for that run.

## Layout

| Partition | Type | Content |
|---|---|---|
| 1 boot, 64 MB | FAT32 | Pi firmware, kernel `Image`, device trees, `config.txt`, `cmdline.txt`, optional `tvbench-wifi.conf` and `tvbench.env` |
| 2 root | squashfs (xz), read only | the whole system |
| 3 data, 64 MB, grown to fill the card on first boot | ext4 | credentials, poster cache, saved wifi |

Partitions are found by `PARTUUID=7b3c0bee-NN`. The root is mounted read only and `/var` is a tmpfs. The launcher writes only under `/data/tvbench` (`config/` with `providers.toml` and `credentials.json`, `cache/` for posters). `tvbench-growdata.service` grows partition 3 and its filesystem to the end of the card at boot.

## Size against the 400 MB budget

The image file is 240648704 bytes (229.5 MiB), 60 percent of the budget, 178 MB under it. The first boot grows the data partition, so the card use is larger but the flashed image is this size.

| Part | Size |
|---|---|
| boot partition (24.7 MB used of 64 MB) | 64 MiB |
| root squashfs | 101.5 MiB |
| data partition | 64 MiB |

The root is 169 MB of `/usr/lib` and 103 MB of `/usr/bin` before compression. The launcher binary is 22 MB, ffmpeg libraries about 16 MB for libavcodec, the V3D Vulkan driver 12 MB.

## Wifi and network

Ethernet gets an address from NetworkManager's DHCP. For wifi, put a file `tvbench-wifi.conf` on the boot partition (the FAT partition, readable from any computer):

```
ssid=My Network
psk=my password
country=IE
```

`tvbench-wifi.service` runs only when that file exists, creates a NetworkManager connection from it and brings it up. The first boot setup screen also scans and joins wifi with the remote and the on screen keyboard (it calls `nmcli`). Saved connections live on the data partition.

Extra launcher environment variables go in `tvbench.env` on the boot partition, one `NAME=value` per line.

## Flash by hand

Check the device name twice, this erases it.

```bash
lsblk
sudo dd if=out/tvbench-pi5.img of=/dev/sdX bs=4M conv=fsync status=progress
sync
```

Or use the flash tool from issue #1924 when it lands.

## Verified

Under `qemu-system-aarch64 -M virt` (software rendering only, no host GPU), serial log in `docs/image/home-serial-excerpt.txt`:

- the kernel boots (Linux 6.18.7 for the virt machine, not the Pi kernel)
- the read only squashfs root mounts
- systemd starts, `/data` mounts, the data partition resize step runs
- seatd starts, the `tvbench.service` unit starts cage as the unprivileged `tvbench` user, cage takes the DRM output
- the launcher draws: with no config it shows the first boot setup screen (`docs/image/setup-screen.png`), with `TVBENCH_SKIP_SETUP=1` it shows Home with the demo provider (`docs/image/home-demo.png`)
- the userland is the same one the Pi image is built from, including the aarch64 release launcher binary

The Pi 5 image itself was built successfully: kernel with the Raspberry Pi bcm2712 config, all three device trees, firmware, the partition table, the boot partition contents and the user and group tables were inspected in the output.

## NOT verified, check by booting the card

- the real Pi 5 boot: firmware loading `Image`, the kernel starting on bcm2712 with this `cmdline.txt` and the `PARTUUID` root
- V3D 7.1 Vulkan (the launcher on `broadcom_icd`) and VC4 KMS: the Pi image has no software Vulkan fallback, so a V3D failure shows as a black screen. Look at `journalctl -u tvbench`
- HDMI output at 1080p and 4K, `hdmi_enable_4kp60`, overscan
- hardware HEVC decode and any mpv playback. The player (#1948) is not in this image yet, mpv is only installed
- HDMI CEC
- wifi on the Pi 5 (brcmfmac firmware names for the Pi 5 are linked to the Pi 4 files and are a guess)
- remote and USB keyboard input on the real device
- audio over HDMI
- the first boot data partition grow on a real SD card
- boot time, and the serial console `ttyAMA10` on the debug header
- shutdown and power loss behaviour with the read only root

Nothing here was flashed to a card by the worker.
