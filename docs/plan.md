# tvbench slice plan

Platform: Linux kiosk (Buildroot, cage, Rust launcher, libmpv, RAUC). See `docs/analysis.md`.

Rules for every slice: approved languages only (Rust, bash, TypeScript with bun and Vite for web parts, Kotlin only for Android glue, no plain JavaScript), no code comments, no torrent or debrid or pirated sources, no Google service as a requirement. Every slice that touches a UI follows the frontend-design skill and is checked with screenshots at 1920x1080 and 3840x2160. A slice marked HW has a step only the user can do with a real Pi 5 and a TV. The worker does everything else and states the hardware step in the issue.

Issue numbers are filled in the table at the end once the slices are filed.

## Slices

### S1. Image build skeleton (g1)
Buildroot external tree with a Pi 5 defconfig: Raspberry Pi kernel, cage, a placeholder launcher binary that draws a full screen test pattern, no networking beyond DHCP. Script `scripts/build-image.sh`.
Proof: the build finishes in CI or on the build host and produces `out/tvbench-pi5.img`, size reported and checked against a 400 MB budget. HW: the user boots it and sees the pattern.

### S2. Flash script and image writer (g1)
A Rust crate `tvbench-flash` and `scripts/flash.sh`: pick a removable device, refuse system disks, write the image, verify by checksum read back.
Proof: unit tests for the device filter on fixture listings, an integration test that writes to a loop file and verifies it.

### S3. UI toolkit spike on the Pi 5 (g2)
Same scrolling poster rail in egui and in Slint, 60 fps target, frame time log at 1920x1080 and 3840x2160. Pick one and record it in `docs/ui-toolkit.md`.
Proof: frame time numbers for both toolkits on the real Pi 5. HW: the user runs the two binaries and sends the logs. Until then the worker builds both and runs them headless on a desktop for the baseline.

### S4. Launcher shell and home screen with mock data (g2)
Launcher crate: theme, focus model, rails (continue watching, recently added, libraries), hero banner, top bar with clock. Mock data only. Layout works at 1080p and 4K through a scale factor, with safe margins for TV overscan.
Proof: focus navigation unit tests, screenshots at both TV sizes, a headless render test.

### S5. Remote key map and CEC (g2)
Input layer that maps keyboard, USB remote, IR (kernel rc keymaps) and CEC key events to one `Key` enum. CEC through the kernel framework or libcec: power on the TV, claim the active source, forward remote keys.
Proof: mapper unit tests with recorded event fixtures. HW: the user checks power on, input switch and OK, Back, arrows with the TV remote.

### S6. Source trait and Jellyfin source (g3)
`Source` trait in its own crate: libraries, items, item detail, search, resume points, stream request. Jellyfin implementation over its HTTP API with quick connect login (no cloud account). A fake source for tests.
Proof: trait contract tests run against the fake and against a recorded Jellyfin fixture.

### S7. Jellyfin browsing in the home screen (g3)
Wire the home screen to the Source trait: rails from the server, detail page, search with an on screen keyboard, poster cache on disk with size limit.
Proof: tests against the fake source, screenshots at both TV sizes with real posters from a fixture library.

### S8. Playback with libmpv (g3)
Playback screen: libmpv through DRM prime, OSD with seek, audio and subtitle tracks, resume position reporting to Jellyfin, direct play first and server transcode when the codec is software only at 4K.
Proof: a playback state machine with unit tests. HW: the user plays an HEVC 4K60 file, an H.264 1080p file and an AV1 file and reports dropped frames.

### S9. First boot setup (g1)
First boot flow: wifi if no ethernet, find Jellyfin by its UDP discovery, quick connect, remember the server. No account, no telemetry.
Proof: setup state machine tests, screenshots at both sizes.

### S10. A/B update with RAUC (g4)
Partition layout with two root and boot slots, RAUC with a custom firmware backend using tryboot as in the Bootlin write up, signed bundles, an update checker in the launcher that downloads from a configurable URL.
Proof: bundle build in the image build, install tested in a QEMU run of the RAUC slot logic where possible. HW: the user installs a bundle on a Pi 5.

### S11. Rollback proof and health check (g4)
A boot health check service that marks the slot good only after the launcher reports a drawn frame. A deliberately broken bundle is part of the test set.
Proof: the broken bundle falls back to the old slot. HW: this must be shown on a Pi 5, the issue lists the exact steps.

### S12. Bootable USB maker in the bench-suite launcher (g1)
Add a "make a tvbench USB or SD card" action to the bench-suite launcher, reusing the `tvbench-flash` crate: download or pick an image, choose a device, write, verify. The bench-suite repo is not in this checkout, so the worker first finds how that launcher registers tools and files the integration issue in that project if it is out of reach.
Proof: unit tests with a loop file, screenshot at desktop and phone width.

### S13. Phone remote app (g2)
A small LAN control service on the box (Rust, authenticated by a pairing code shown on the TV) and a web remote written in TypeScript with bun and Vite and Preact, served by the box. D pad, text entry for search, play and pause, volume.
Proof: protocol tests, a headless browser run at phone width with screenshots, pairing test.

### S14. Apps catalogue (g1)
Decide what runs on a TV box without Google: first party sources only (Jellyfin, later local files and DLNA), web apps for services that have a browser site through a kiosk browser profile, and a written list of what does not work (DRM streaming services need Widevine, which the Pi 5 image does not have). A catalogue file format and a launcher row that reads it. No torrent, debrid or pirated entries.
Proof: catalogue parser tests, a doc listing each app with a verdict, screenshots of the row.

### S15. Boot time budget (g1)
Measure and cut boot time: systemd or BusyBox init trimming, launcher start before the network is up. Target: home screen in under 10 seconds from power on.
Proof: a boot timeline log. HW: the user confirms the number with a stopwatch on the Pi 5 and a TV.

## Order

S1 and S2 first. S3 needs S1 (or a desktop baseline). S4 follows S3. S5, S6 follow S4 and S1. S7 follows S4 and S6. S8 follows S6 and S1. S9 follows S7. S10 follows S1. S11 follows S10 and S4. S12 follows S2. S13 follows S5 and S6. S14 follows S4. S15 follows S9.

## Issues

S1 #1923, S2 #1924, S3 #1925, S4 #1928, S5 #1930, S6 #1929, S7 #1931, S8 #1932, S9 #1933, S10 #1926, S11 #1934, S12 #1927, S13 #1935, S14 #1936, S15 #1937.
