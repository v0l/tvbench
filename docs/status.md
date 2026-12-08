# Status

What has been run, and where. This is the only place that records hardware results. The states are:

- works in tests: covered by `cargo test` or a repository script, with fakes for the hardware
- works in qemu: seen in the qemu `virt` image, software rendering and decode
- works on real hardware: run on the real device
- not yet tried: nothing has run it

No Raspberry Pi 5 has booted a tvbench image. Every row below that needs one is not yet tried. Frame times from the test machine are software rendering and say nothing about a Pi.

| Feature | State | How it was checked |
|---|---|---|
| Home, Details, Search, Settings, Library screens | works in tests | in process app tests at the eight window sizes, golden render in `glass_bench_render` |
| Focus, pointer, touch, keyboard, IME | works in tests | `tv-core` input tests and `tv-app/tests/input.rs` |
| Jellyfin browse, search, progress, Quick Connect | works in tests | provider suite against a real Jellyfin container started for the run |
| Emby, DLNA, radio, local folder providers | works in tests | provider suite against fake servers |
| Out of process providers | works in tests | provider suite against `tvbench-demo-provider` |
| Player controls, tracks, chapters, speed, HLS variants | works in tests | `lumina-video-core` tests on lavapipe with generated media |
| Player overlay, subtitles, trickplay thumbnails | works in tests | `tv-app` player tests with a fake backend |
| Audio sink policy, 7.1 down to stereo | works in tests | fake sink in `audio_policy` tests |
| Playback frame pacing | works in tests | `frame_pacing.rs`, `playbench` on lavapipe and an NVIDIA GPU |
| First boot setup, wifi list, wired link detection, source grid, add another, skip | works in tests | setup state machine and app journeys with fake network and fake connectors, layout at 8 sizes |
| Discovery on a real LAN (Jellyfin, Emby, DLNA) | works only against loopback fakes | Jellyfin: unicast question to the user's server at 10.100.2.34:7359 through the connector parsed its reply (`tests/lan_discovery.rs`, `TVBENCH_DISCOVERY_TARGET`). The 255.255.255.255 broadcast does not cross VLANs from this desktop. Emby and DLNA: fakes only |
| Phone remote and pairing | works in tests | `tv-remote` protocol tests and a headless browser at phone width |
| Apps catalogue and row | works in tests | parser tests and `tests/apps_row.rs` |
| A/B slot logic, tryboot, mark good, rollback | works in tests | `tv-update` simulator against a model of the Pi firmware, real scripts with fake tools |
| Bundle build, signature, wrong key refused | works in tests | `scripts/build-bundle.sh` and `rauc info` in CI |
| Release key rule in the image build | works in tests | `crates/tv-update/tests/postbuild.rs` |
| Card writer device filter and verify | works in tests | loop file tests in `tvbench-flash` and `tvbench-usb` |
| Boot units and diagnostics scripts | works in tests | `scripts/test-boot-units.sh` against fakes |
| Pi 5 image build | works in tests | image builds, size 360 MiB of the 400 MB budget, contents inspected |
| Image boots to the launcher | works in qemu | `scripts/qemu-boot.sh`, serial log and screen dump |
| Video plays with sound from a local file | works in qemu | software H.264 and AAC, virtio sound received PCM |
| Launcher crash evidence kept across restarts | works in qemu | five forced crashes recorded, next boot says unclean |
| SSH by key | works in tests | `scripts/check-ssh.sh` checks the built target for key only login |
| Kiosk cursor hidden | not yet tried | NOT VERIFIED ON HARDWARE. `cursor_policy` tests cover the policy and that a transparent 1x1 cursor plus set_cursor_visible(false) is requested at start and again on cursor enter, focus, resize, fullscreen change and first pointer motion, through a fake window. The compositor was never seen. The winit part goes away when the direct display kiosk lands. On box check: plug a USB mouse, move it, no pointer may appear on the home screen; unplug and replug it and move it again; open the player overlay and a menu with the remote, and move the mouse over them, still no pointer |
| Boot on a Pi 5 (firmware, kernel, modules vc4 and v3d) | not yet tried | |
| V3D rendering, 1080p and 4K output | not yet tried | |
| Hardware HEVC decode and DMABuf import | not yet tried | |
| HDMI audio | not yet tried | |
| HDMI CEC wake, input switch, remote keys | not yet tried | |
| Wifi on the Pi 5 | not yet tried | |
| First boot data partition grow on a card | not yet tried | |
| Tryboot, mark good and rollback on the real firmware | not yet tried | |
| Display link format reading (RGB or 4:2:2) | not yet tried | |
| Boot time under 10 seconds | not yet tried | |
| Quality ladder and frame times on V3D | not yet tried | |
| Edge anti-aliasing at every quality level | works in tests | edge error limits hold at High, Medium and Low on llvmpipe, not yet tried on a real Pi 5 |
| Web apps in a kiosk browser | not yet tried | no browser is in the image |
| HDR output, audio passthrough | not yet tried | not implemented, SDR and PCM only |
| Dolby Vision profiles 5, 7, 8.1, 8.2, 8.4 | works in tests | plays as HDR10, HLG or mapped with the RPU in software on lavapipe, not verified on a TV, see dolby-vision.md |
| Writing a real card with the USB maker | not yet tried | only loop files were written |
