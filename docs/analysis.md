# Platform analysis for the tvbench image

Issue 1921. Research only, no image was built and no hardware was touched.

## Question

What is the best base for a flashable TV box image on a Raspberry Pi 5 (4K at 60 Hz, HDMI CEC, hardware video decode, remote navigation, boots to the home screen in seconds) that gives a smooth modern home screen and plays Jellyfin, with no Google services and no ads?

## Recommendation

Option 2: a Linux kiosk image built with Buildroot, running the cage Wayland kiosk compositor, with a Rust launcher (egui first, Slint as the fallback) and libmpv for playback. Jellyfin is reached through its HTTP API. Updates use RAUC with two root slots and the Pi firmware tryboot flag.

Reasons:

1. It is the only option where the home screen is ours and the whole stack is open. Android TV drags in the Android framework, a permissive SELinux and a licence that forbids commercial use of the Pi parts. Kodi is the thing the user rejected.
2. The Pi 5 decodes HEVC in hardware through the stateless V4L2 driver (rpi-hevc-dec). Linux gives us the full path (libmpv, ffmpeg, DRM prime, Mesa v3d). Android on the same board is limited to H.265 in hardware too, so Android has no codec advantage.
3. A/B updates with automatic fallback are proven on the Pi 5 with RAUC and the firmware tryboot flag (Bootlin write up). The Android build updates by flashing a zip in recovery, which has no automatic way back.
4. Boot time and image size are ours to control. A Buildroot image with no systemd units beyond what we need is the shortest path to "home screen in seconds".
5. Everything we need to write is Rust, matching the approved languages. Android would need a Kotlin launcher plus a de-Googled build we do not control.

The risk of option 2 is that we own the whole stack: the remote and CEC paths, HDR handoff, audio passthrough and the home screen smoothness are ours to prove. The plan front loads those proofs (slices 3, 4 and 8) so a failure shows early, and the Android route stays documented as the fallback.

## Comparison

| | 1. Android TV (KonstaKANG LineageOS) | 2. Linux kiosk, Rust launcher | 3. LibreELEC or Kodi fork |
|---|---|---|---|
| Proven on Pi 5 today | LineageOS 24.0 Android TV (Android 17), build 20261118, plus 23.2, 22.2, 21 and 20 builds listed. Working per the page: HDMI audio, V3D OpenGL and Vulkan, hardware video decode for H.265 only, HDMI and HDMI CEC, IR remotes, Bluetooth, Wifi. Source: konstakang.com/devices/rpi5/LineageOS24-ATV/ | Pieces proven separately: Buildroot has `configs/raspberrypi5_defconfig` (github.com/buildroot/buildroot). RAUC A/B on Pi 5 with firmware tryboot (bootlin.com/blog/safe-updates-using-rauc-on-raspberry-pi-5/). HEVC 4K60 hardware decode via the stateless V4L2 driver, used by Chromium on Pi 5 (github.com/sslivins/chromium-rpi-hevc, needs Mesa v3d with SAND128 support). Nobody ships this exact combination: unverified as a whole | LibreELEC supports Pi 5 since the dev update of 28 Sep 2023 (libreelec.tv/2023/09/28/rpi5-support/): HEVC 4K60 hardware, H.264 and AV1 in software, 4K30 VP9 fine, 4K60 VP9 drops frames |
| Video decode | H.265 hardware only. Emteria (10 Sep 2026) says the Android codec config caps hardware H.264 at 1080p60 on Pi 4 and reports Pi 5 chooses differently; the details were not readable in the fetch, so unverified | HEVC hardware. H.264, AV1 and VP9 in software on the four A76 cores (LibreELEC: 1080p easy, 4K H.264 test media played). Same silicon limit as every option | Same as option 2 |
| CEC | Listed as working on the build page | libcec or the kernel CEC framework with cec-ctl. Pi 5 has HDMI CEC in the kernel. Not tested here: unverified, needs a TV | Kodi has built in CEC. Not mentioned on the LibreELEC page, unverified |
| HDR and passthrough | Not listed on the build page: unverified | HDR metadata from mpv through DRM is possible in principle, unverified on Pi 5. Passthrough over HDMI through ALSA, unverified | Kodi supports both on Pi 4, Pi 5 state unverified |
| Google services | Not required. The build has an updater that backs up and restores GApps, so it expects GApps to be optional. Chromecast is unsupported on uncertified devices. A de-Googled image is then the build without the GApps zip, plus a launcher replacing the stock one and F-Droid style app sources. Unverified without flashing | None | None |
| Missing | Own launcher in Kotlin, Jellyfin Android TV app wiring, SELinux is permissive, no userdata encryption, Widevine is lost on OTA, the maintainer marks older releases discontinued | Everything above the kernel: image build, launcher, input, CEC, playback, updater, USB maker | A new UI. Kodi skins are XML and Python style, the user finds LibreELEC's UI bad and laggy |
| Work to close | Large and mostly outside our control: we cannot rebuild the Android image (the Pi specific parts are CC BY NC SA), so we depend on one maintainer | Large but all ours: 12 slices in docs/plan.md | Writing a skin on a framework the user rejected |
| Update and recovery | Recovery flashable OTA zip. Not possible to OTA from builds older than 20260128, a clean install is required. Manual changes to /boot are not preserved. No automatic rollback | RAUC A/B slots, firmware tryboot, automatic fallback to the previous slot (Bootlin, tested on Pi 5 by them). We must still prove the fallback with a deliberately broken update on real hardware | LibreELEC updates by dropping a tar in a folder, with the old image kept as a manual rollback. A/B not proven. Unverified |
| Licence | Build is for personal and educational use only, not commercial (CC BY NC SA 4.0 parts). Jellyfin Android TV is GPL 2.0 (github.com/jellyfin/jellyfin-androidtv). LineageOS is Apache 2.0 with GPL 2 kernel (general knowledge, unverified here) | Our code MIT. cage is MIT (github.com/cage-kiosk/cage). egui is MIT or Apache 2.0. Slint is GPLv3, royalty free or commercial (github.com/slint-ui/slint). libmpv is GPL or LGPL by build flag, libcec is GPL 2, so the image as a whole ships under GPL terms and sources must be offered | GPL 2 (Kodi, general knowledge, unverified here) |
| Image size | The zip size was not shown on the page: unverified. Android images of this kind are in the low gigabytes (unverified) | Estimate 150 to 300 MB for the root slot with Mesa, ffmpeg, libmpv and the launcher. Unverified until slice 1 builds it | LibreELEC Pi image is a few hundred MB (general knowledge, unverified) |
| Verdict | Fallback only. Good hardware coverage, poor control, no rollback, licence blocks sharing images | Chosen | Rejected: the UI is the thing we are replacing. Kept from it: the lesson that HEVC is the only hardware codec, and the codec test media list |

## Pi 5 facts that shape the plan

1. The BCM2712 has no H.264 hardware decoder. It has an HEVC decoder (4K60) exposed as a stateless V4L2 device by the rpi-hevc-dec driver, which needs the Raspberry Pi kernel flavour, not mainline. Sources: libreelec.tv (28 Sep 2023), github.com/sslivins/chromium-rpi-hevc, Phoronix report on the driver (page blocked, only the search snippet was read).
2. AV1 and VP9 are software decoded. 4K60 of those drops frames. The Jellyfin server should transcode those for the box, or the box should show a warning. The launcher marks codecs by "direct play", "software" or "needs transcode".
3. The Pi firmware, not U-Boot, is the bootloader for A/B on Pi 5 because U-Boot lacks PCIe support for the BCM2712 (Bootlin). The `boot_partition=N` conditional in config.txt needs rpi-eeprom 2025-03-10 or later.
4. Smoothness of egui and Slint on the V3D GPU at 4K was not found in any source. It is unverified and slice 3 measures it with a frame time budget before the home screen is built.
5. Raspberry Pi's own documentation site and Phoronix refused automated reads, so claims that only they could confirm are marked unverified.

## Sources read

Read in the session that wrote this file (the build page shows a build stamp of 20261118, so the dates below are as published):

1. konstakang.com/devices/rpi5/ and the LineageOS 24.0, 23.2 and 22.2 Android TV pages (24.0 read in full for the first half).
2. libreelec.tv/2023/09/28/rpi5-support/ (Sep 2023).
3. bootlin.com/blog/safe-updates-using-rauc-on-raspberry-pi-5/ (summary only).
4. github.com/sslivins/chromium-rpi-hevc (no dates on the page).
5. github.com/buildroot/buildroot configs/raspberrypi5_defconfig (existence only, contents not shown).
6. github.com/cage-kiosk/cage, github.com/slint-ui/slint, github.com/jellyfin/jellyfin-androidtv (licences).
7. emteria.com/blog/raspberry-pi-android-video-decode-limits (10 Sep 2026, truncated).
8. Search result snippets: Jeff Geerling "Can the Raspberry Pi 5 handle 4K", Raspberry Pi forums "RPi5 Codec confusion", RAUC integration docs.

## What could not be verified

Needs a Pi 5 and a TV, which this run does not have:

1. 4K60 output with HDR from the Linux kiosk, and the HDMI mode switch for 24 Hz content.
2. CEC: TV power on, input switch and remote key forwarding.
3. egui and Slint frame times on the Pi 5 GPU at 1920x1080 and 3840x2160.
4. Cold boot to home screen time, and the target of under 10 seconds.
5. The A/B fallback after a deliberately corrupt update.
6. Audio passthrough of AC3, EAC3 and DTS over HDMI.
7. Whether a de-Googled Android image boots and runs the Jellyfin Android TV app without GApps.

Not verified from sources: the sizes of every image, the licence of LineageOS and Kodi, and the Pi 5 H.264 limits in the Android stack.
