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
| 1 control, 8 MB | FAT16 | `autoboot.txt`, optional `tvbench-wifi.conf` and `tvbench.env`. Mounted at `/boot` |
| 2 boot A, 40 MB | FAT32 | Pi firmware config, kernel `Image`, device trees, `config.txt`, `cmdline-a.txt`, `cmdline-b.txt` |
| 3 boot B, 40 MB | FAT32 | same as boot A |
| 5 root A, 120 MB | squashfs (xz), read only | the whole system |
| 6 root B, 120 MB | squashfs (xz), read only | the whole system, a copy of root A on a fresh card |
| 7 data, 32 MB, grown to fill the card on first boot | ext4 | credentials, poster cache, saved wifi, RAUC state |

Partition 4 is the MBR extended partition that holds 5 to 7. The slot design, RAUC setup, signing and failure handling are in docs/updates.md.

Partitions are found by `PARTUUID=7b3c0bee-NN`. The root is mounted read only and `/var` is a tmpfs. The launcher writes only under `/data/tvbench` (`config/` with `providers.toml` and `credentials.json`, `cache/` for posters). `tvbench-growdata.service` grows partition 7 and its filesystem to the end of the card at boot.

## Player stack

The launcher plays video with `lumina-video-core` (docs/player.md), which decodes with GStreamer on Linux. The image carries GStreamer 1.24.13 and no mpv. What lumina asks for at run time (`linux_video.rs` in lumina-video): `uridecodebin3` and `playbin3` for demuxing and decoder selection, `queue2`, `vapostproc` when a VA-API driver exists (the Pi has none, so it takes the `videoconvert` path to an `appsink` with NV12 caps, still `video/x-raw(memory:DMABuf)` when the decoder offers it), `audioconvert`, `audioresample`, `volume`, and `alsasink` as the audio sink (`autoaudiosink` as the fallback, pulse and pipewire only by environment variable).

| Package | Plugins enabled | Why | Licence |
|---|---|---|---|
| gstreamer1 | core, coreelements, typefind | pipeline, queue2, base classes | LGPL-2.1+ |
| gst1-plugins-base | app, playback (uridecodebin3, playbin3, decodebin3), typefind, audioconvert, audioresample, volume, videoconvertscale, alsa, opus, ogg, vorbis | the elements named above, ALSA output, Opus and Vorbis audio | LGPL-2.1+ |
| gst1-plugins-good | isomp4, matroska, audioparsers, autodetect, id3demux, souphttpsrc (plus avi, wavparse from defaults) | mp4 and mkv demuxers, aac and ac3 parsers, http streams from Jellyfin | LGPL-2.1+ |
| gst1-plugins-bad | v4l2codecs, videoparsersbad, mpegtsdemux, hls, waylandsink (default) | `v4l2slh265dec` and the other stateless decoders for the Pi 5 HEVC block, h264 and h265 parsers, mpeg ts, HLS from Jellyfin transcodes | LGPL-2.0+ (no GPL plugin is enabled: no faad, x265, mpeg2enc, dvdread) |
| gst1-libav | libav decoders | software decode for what has no V4L2 decoder (h264 on the Pi 5, aac, ac3, eac3, mp3, flac, dts, truehd) and for the qemu proof | LGPL-2.1+ |
| ffmpeg (for gst1-libav) | decoders limited to h264, hevc, mpeg2video, mpeg4, vp9, vc1, aac, aac_latm, ac3, eac3, mp3, mp2, flac, dca, truehd, pcm; no encoders, muxers, demuxers, ffmpeg binary or devices | libavcodec for gst1-libav | LGPL-2.1+ because `BR2_PACKAGE_FFMPEG_GPL` and `BR2_PACKAGE_FFMPEG_NONFREE` are off, so configure runs without `--enable-gpl` and `--enable-nonfree` |
| glib-networking, libsoup3 | gio TLS module, http client | souphttpsrc over https | LGPL-2.1+ |
| libgudev, opus, xkeyboard-config | | v4l2codecs needs libgudev, the opus plugin needs libopus, cage needs keymaps (without them no key reaches the launcher) | LGPL-2.1+, BSD-3-Clause, MIT |

No gst1-plugins-ugly and no GPL only plugin is installed. gst1-libav and ffmpeg stay LGPL as long as `BR2_PACKAGE_FFMPEG_GPL` stays off. DMABuf import into wgpu on V3D is done by lumina through `VK_EXT_external_memory_dma_buf` and is not verified here.

The qemu kernel also gets virtio sound (`CONFIG_SND_VIRTIO`) so the audio sink has a device to open.

## Size against the 400 MB budget

The image file is 377489408 bytes (360.0 MiB), 90 percent of the 400 MB (419430400 byte) budget, after the A/B layout with RAUC. The squashfs root is 107376640 bytes (102.4 MiB) in a 120 MiB slot, and `scripts/build-bundle.sh pi5` makes a 118486367 byte (113 MiB) signed bundle from it. The image before the A/B change was 241136128 bytes. The first boot grows the data partition, so the card use is larger but the flashed image is this size.

| Part | Size |
|---|---|
| control partition | 8 MiB |
| boot A and boot B | 40 MiB each |
| root A and root B | 120 MiB each (102.4 MiB used) |
| data partition | 32 MiB |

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
- playback: with a LocalFolder provider pointing at a generated 10 s H.264 and AAC clip on the boot partition, Select on Home starts the real lumina player. The decoded frames reach the screen (`docs/image/qemu-playback.png`, burned in timecode 3.040 s and frame 76 with the player bar drawn over it) and the virtio sound card receives non silent PCM from `alsasink` (peak -17.7 dB in the qemu wav capture). Decode is software (`avdec_h264` through gst1-libav) on llvmpipe, which is expected in qemu

The Pi 5 image itself was built successfully: kernel with the Raspberry Pi bcm2712 config, all three device trees, firmware, the partition table, the boot partition contents and the user and group tables were inspected in the output.

## NOT verified, check by booting the card

- the real Pi 5 boot: firmware loading `Image`, the kernel starting on bcm2712 with this `cmdline.txt` and the `PARTUUID` root
- V3D 7.1 Vulkan (the launcher on `broadcom_icd`) and VC4 KMS: the Pi image has no software Vulkan fallback, so a V3D failure shows as a black screen. Look at `journalctl -u tvbench`
- HDMI output at 1080p and 4K, `hdmi_enable_4kp60`, overscan
- hardware HEVC decode with `v4l2slh265dec` on the Pi 5 and the V3D DMABuf import into wgpu: the qemu proof ran software decode into a CPU copy
- 4K playback, and audio over HDMI (qemu used a virtio sound card)
- HDMI CEC
- wifi on the Pi 5 (brcmfmac firmware names for the Pi 5 are linked to the Pi 4 files and are a guess)
- remote and USB keyboard input on the real device
- audio over HDMI
- the first boot data partition grow on a real SD card
- boot time, and the serial console `ttyAMA10` on the debug header
- shutdown and power loss behaviour with the read only root

Nothing here was flashed to a card by the worker.
