# Status

What has been run, and where. This is the only place that records hardware results. The states are:

- works in tests: covered by `cargo test` or a repository script, with fakes for the hardware
- works in qemu: seen in the qemu `virt` image, software rendering and decode
- works on real hardware: run on the real device
- not yet tried: nothing has run it

No Raspberry Pi 5 has booted a tvbench image. Every row below that needs one is not yet tried. Frame times from the test machine are software rendering and say nothing about a Pi.

| Feature | State | How it was checked |
|---|---|---|
| Fuzzy search (tuner, IPTV, radio, local folder, demo, merged list) | works in tests | `tv_core::text_match`: accent and width fold, number words and roman numerals, tokens in any order, initials, joined words, typo tolerance (0 edits under 4 letters, 1 up to 7, 2 above), ranking, matched span and "Did you mean". Uses `unicode-normalization` (MIT or Apache 2). 20 000 candidates in release on the build host: median about 4.4 ms, p99 10 to 14 ms per query on one thread (five runs, host load average 8 to 16), off the render thread through `Job`. The p99 is under the 16.7 ms frame but the bound that is asserted is the 90 ms key repeat interval of `InputConfig::default()`, because a search must finish before the next typed letter. Tiers rank exact, prefix, word prefix, whole word tokens, digit glued tokens (`c4` against `Cúla4`), joined words, initials, substring, typos |
| Home, Details, Search, Settings, Library screens | works in tests | in process app tests at the eight window sizes, golden render in `glass_bench_render` |
| Focus, pointer, touch, keyboard, IME | works in tests | `tv-core` input tests and `tv-app/tests/input.rs` |
| One navigation tree, top menu as a shell region, focus memory, Up from library filters reaches the menu | works in tests | `tv-app/tests/navigation.rs`: table driven over every destination and pushed screen, seeded random keys, menu rect at nine sizes, pointer, remote Up in `tests/remote.rs`; not tried on the box |
| Arrow keys reach the top menu with an idle mouse attached | unconfirmed on the box | `tv-app/tests/navigation_keys.rs`: every screen and settings row through key, evdev and CEC events, and a replay of the logged idle mouse (a lone 1 px move every 2 to 28 s, seen from the Pi's Logitech G102 over 30 minutes) for a minute of simulated time; not confirmed on the Pi until the arrows are pressed on a build with the fix |
| Jellyfin browse, search, progress, Quick Connect | works in tests | provider suite against a real Jellyfin container started for the run |
| Emby, DLNA, radio, local folder providers | works in tests | provider suite against fake servers |
| Out of process providers | works in tests | provider suite against `tvbench-demo-provider` |
| Player controls, tracks, chapters, speed, HLS variants | works in tests | `lumina-video-core` tests on lavapipe with generated media |
| Player overlay, subtitles, trickplay thumbnails | works in tests | `tv-app` player tests with a fake backend |
| Audio sink policy, 7.1 down to stereo | works in tests | fake sink in `audio_policy` tests |
| Playback frame pacing | works in tests | `frame_pacing.rs`, `playbench` on lavapipe and an NVIDIA GPU |
| First boot setup, wifi list, wired link detection, source grid, add another, skip | works in tests | setup state machine and app journeys with fake network and fake connectors, layout at 8 sizes |
| Live TV from a tuner: SAT>IP, HDHomeRun, local DVB, channel scan, EIT guide | works in tests | NOT VERIFIED ON HARDWARE. `tv-providers` tuner unit tests (PAT, SDT, NIT, PMT, EIT, TDT, TOT parsers with a mutation fuzz, scan state machine, query builder, DVB v5 property builder against a fake frontend), `tests/tuner.rs`, `tests/hdhomerun.rs`, `tests/satip_discovery.rs` against a fake RTSP and RTP server, a fake HDHomeRun and a recorded SSDP reply, and `tv-app/tests/live_tv.rs` (channel list, zapping, tuner screen, signal and zap time in the info panel, stills at 1280x720, 1920x1080, 3840x2160 and 390x844). A real minisatip v2.0.226 (two DVB-S2 frontends) was read: `/desc.xml` and `/state.json` are fixtures. The box (one LNB cable, on its second input, minisatip started with `-e 1`) was then run for real over the HTTP form. The user's exact playlist URL (10847 `pol=h`, `fec=34`) got no lock: level 69 of 255, quality 0, no bytes. The same transponder on `pol=v` without `fec` locked (level 83 percent, quality 86 percent, about 300 kB in 10 s) and the live PAT (12 programs), SDT (BBC One NI, SE, Y&L, Two, Three, CBBC, radio services), NIT (28.2E, tens of transports with frequency, polarity and symbol rate) and EIT parsers read it (19 events, "Homes Under the Hammer" on BBC One Y&L). The scan action path against the live box (plan astra-28.2e, universal LNB, source 1) was cancelled after 4 transponders (all four no signal, queue 36 kept) and resumed to the end: 81 transponders in 1079 s (13 s average; a transponder with no signal costs the 4 s lock wait plus the open, a good one up to 14 s), 217 channels found, 84 encrypted, 133 can be watched, 35 BBC. 10773 h, 10788 v, 10818 v and 11023 h all locked, so horizontal works on this cable, and the NIT led the scan to 12 to 12.4 GHz transponders and 11.2 to 11.7 GHz ones outside the plan. `Provider::frontends` lists only the one enabled frontend (Tuner index 1, in use, 10847 MHz, locked, strength 82, quality 86) and `Provider::signal` follows it. A 15 s capture of PIDs 0, 16, 17, 18 and 20 is the fixture `tests/fixtures/satip/astra_10847_v_tables.ts`, read by `tests/satip_capture.rs`. Rerun with `TVBENCH_REAL_SATIP=http://HOST:8875 cargo test -p tv-providers --features tuner --test real_minisatip -- --ignored --nocapture`. The scan screen was run against the live box through the app path (`tv-app/tests/scan_screen.rs real_minisatip_scan_stills_every_two_seconds`, stills every 2 s at 1280x720): the current block showed searching with signal 0 percent, then locked with signal 82 percent and quality 86 percent on 10847 V, and the service list grew to 5 (BBC One NI HD, CBBC HD, three radio) before the transponder finished; no signal transponders show as dim rows with their seconds. The strength moving during a tune is only seen as 0 then 82, because the HTTP state page is read every 2 s. The screen is not yet checked on a TV. The real DVB ioctl layer (`tuner/dvb.rs`) has never run. HDHomeRun is checked against the published `discover.json` sample only |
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
| Direct display (no cage), the default | works on a Pi 5, the user looked at the TV and it was fine | With a TV on HDMI-A-1 (2560x1440 at 59.95 Hz, EDID 256 bytes) the launcher through `tvbench-start` reached `scanout path: zero copy dma-buf, linear`, wrote the first frame marker within 15 s, and the kernel state showed plane 83 scanning out a 2560x1440 XR24 linear framebuffer on crtc-2, see [display.md](display.md). `TVBENCH_DUMP_FRAME` read back the committed framebuffer: the home screen (menu bar, hero, Continue watching row), 100 percent of pixels not black, no cursor sprite. The user then looked at the TV and reported the screen fine. Menus benchmark at 2560x1440: 16.0 fps, p50 66.7 ms, render bound (cage: 16.6 fps, p50 50 ms). Playback suite on the direct path after the audio sink fix (15 s per cut): 1080p h264 aac 23.8 fps pass, 1080p h264 ac3 24.1 pass, 1080p hevc8 hardware 23.9 pass, 4K h264 10.6 fps FAIL, 4K hevc8 hardware 7.4 FAIL, 4K hevc10 hardware 4.6 FAIL; every cut decodes and plays with audio, the 4K cuts are limited by the CPU converter, see [decode.md](decode.md). The window path under cage ran the same 1080p h264 cut at 16.8 fps with p50 50 ms and 78 percent of frames over budget, and the direct path at 59.4 fps with p50 16.7 ms and 24.0 fps decoded. Hotplug and VT switch on a real screen are not checked. The Debian image built from these debs boots under qemu with ssh and no cage package, see [debian-os.md](debian-os.md). Fakes and lavapipe cover the seat callbacks, uevent parsing, the atomic commit order, the scanout double buffer, a lost flip event and a disconnect, the loop and first frame file, the fallback to cage when cage is installed, and a transient crash after a frame (`scripts/test-boot-units.sh`). On box steps are in [image.md](image.md) |
| Boot on a Pi 5 (firmware, kernel, modules vc4 and v3d) | not yet tried | |
| V3D rendering, 1080p and 4K output | not yet tried | |
| Hardware HEVC decode and DMABuf import | partly works on a Pi 5, display case UNVERIFIED | Headless `scripts/pi-playback-suite.sh` on a Pi 5 with both HDMI ports disconnected: HEVC 8 bit 1080p decodes in hardware (`v4l2slh265dec`) at the source rate. HEVC 4K decodes in hardware but the tiled NV12_128C8 output is converted on the CPU: 6.4 fps (8 bit) and 3.9 fps (10 bit) with the stock player, 19.6 and 12.0 with a four thread converter patch that is not merged, against 24. Measurements and the cause are in [decode.md](decode.md). The original not-negotiated failure was seen with a TV connected and is NOT reproduced: with no display the audio sink failed instead, so the display case needs `TVBENCH_SUITE_MODE=window scripts/pi-playback-suite.sh` with a TV on. DMABuf import into wgpu is not used on this path |
| Warning before playback with no hardware decode, Play transcoded | works in tests, NOT VERIFIED ON HARDWARE | Table and property tests of the decision with the Pi readings from [decode.md](decode.md), the key path, the transcode request profile and stills on lavapipe. Not run on a Pi: the GStreamer decoder caps of `rpi-hevc-dec` (profiles and size limits), the bench measurements being picked up on the box, a real Jellyfin transcode to H.264 or HEVC 8 bit that the Pi then decodes, and the chip on a TV |
| HDMI audio | not yet tried | |
| Updates from Settings on the Debian image | NOT VERIFIED ON HARDWARE | fake `apt-get` and fake status files only, never run against a real apt. On the box, over ssh: `systemctl status tvbench-apt-helper.path` (active), `cat /var/lib/tvbench-updates/status.json` (absent or idle), open Settings, press Check for updates, within a minute the row shows a count and `status.json` has `last_check`; press Install updates twice (list then confirm), then `dpkg -l | grep tvbench` and `ls /var/cache/apt/archives/*.deb` (old debs kept); if `/var/run/reboot-required` exists the Restart to finish row appears and reboots; switch Install security updates automatically on, `cat /etc/apt/apt.conf.d/52tvbench-security-only`, `unattended-upgrade --dry-run -v` lists only security origins, switch it off; `echo 'upgrade; reboot' > /var/lib/tvbench/apt-request/request` as the tvbench user shows Refused in `journalctl -u tvbench-apt-helper`; recovery `apt install package=oldversion` |
| Audio output settings (device, speakers, volume, mute, delay, receiver line) | NOT VERIFIED ON HARDWARE | fake `/proc` trees and fake sinks only. On the box: `cat /proc/asound/cards`, open Settings, Audio output, pick HDMI 1 then HDMI 2 and play a clip each time, set Speakers to 5.1 and play a 5.1 clip, change Volume and Audio delay while it plays, unplug the HDMI cable (a message appears and sound moves to Auto), replug it |
| HDMI CEC wake, input switch, remote keys | not yet tried | |
| Wifi on the Pi 5 | not yet tried | |
| First boot data partition grow on a card | not yet tried | |
| Tryboot, mark good and rollback on the real firmware | not yet tried | |
| Display link format reading (RGB or 4:2:2) | not yet tried | NOT VERIFIED ON HARDWARE. The parser follows the connector to its CRTC and is tested on a real Pi 5 dump (`pi5_hdmi_state_2560x1440.txt`, expected row `2560x1440 60 Hz 8 bit rgb`). On box check: `ssh root@<pi> cat /run/tvbench/hdmi-state`, then read the Display link row in Settings. If it still reads zeros, capture the raw dump with `ssh root@<pi> 'cat /sys/kernel/debug/dri/*/state' > state.txt` (debugfs needs root) |
| Boot time under 10 seconds | not yet tried | |
| Quality ladder and frame times on V3D | works on the Pi, below 60 fps | Headless menus scenario on a Pi 5: 1080p 49 fps at low and medium, 46 at high; 1440p 27 to 29 fps; 4K 13 fps. Down from 33, 27, 23 and 9 fps after the per draw kind shader split in glass_bench. No level holds 60 fps at any size. Per pass table and next costs in [perf.md](perf.md) |
| Edge anti-aliasing at every quality level | works in tests | edge error limits hold at High, Medium and Low on llvmpipe, not yet tried on a real Pi 5 |
| Web apps in a kiosk browser | not yet tried | no browser is in the image |
| HDR output, audio passthrough | not yet tried | not implemented, SDR and PCM only |
| Dolby Vision profiles 5, 7, 8.1, 8.2, 8.4 | works in tests | plays as HDR10, HLG or mapped with the RPU in software on lavapipe, not verified on a TV, see dolby-vision.md |
| Writing a real card with the USB maker | not yet tried | only loop files were written |
| Sources load by themselves when the network comes up late | works in tests | `tv-app/tests/network_retry.rs` and the monitor tests in `tv-core/src/network.rs` use fake probes and fake /sys and /proc trees. NOT VERIFIED ON HARDWARE. On box check: unplug the cable, run `systemctl restart tvbench`, see "No network" and the banner, plug the cable, Home loads by itself within a few seconds with no key pressed; repeat with Wi-Fi turned off and on |
| Network settings: status, Wi-Fi join, forget and disconnect, DHCP or static address with a 20 second keep prompt, device name, connection test | works in tests | `tv-core` request grammar, engine and helper tests with a fake nmcli on the test's own PATH and fake sys trees, `tv-app/tests/network_settings.rs` with a fake backend at ten sizes. NOT VERIFIED ON HARDWARE. On box: (1) Settings, Network, Wi-Fi, pick your network, type the password, see Connected and the top line say the address; unplug the cable first to prove it works alone. (2) Addressing, Manual, enter a free address in your subnet with your router as gateway, Apply, and do NOT press Keep: after 20 seconds the old settings return and `ip addr` shows the old address. (3) Repeat and press Keep: the address stays after `systemctl restart tvbench-net`. (4) Device name, set `den`, then `hostnamectl` shows it and `ping den.local` works if mDNS is on the image. (5) Wrong password shows The password was not accepted and leaves no saved network. |
| Adding a source keeps every existing source | works in tests | `tv-app/tests/data_loss.rs` and the `sources` tests in `tv-core`. NOT VERIFIED ON HARDWARE until a source is added on the box |

## Config files on the box

All live in the config directory (`/data/tvbench/config` on the box, `TVBENCH_CONFIG_DIR` in tests). Every write first copies the old file to `<name>.bak`, one generation, mode 600.

| File | What holds the truth | What writes it | On a parse error |
|---|---|---|---|
| `providers.toml` | the file, read through the on disk `Book`; the app holds that book whenever it has a config dir, also right after first run setup | `Book` add, edit, remove, move, enable, option. A write that drops a source that is on disk is refused unless it is a remove | the file is kept, `providers.toml.bak` is made if no good one exists, the library is empty, a toast names the file and the bak, and nothing is written until the file is fixed |
| `credentials.json` | the file, through `FileCredentials` | `Book` when a source is added, edited, signed out or removed | the file is kept as `credentials.json.bak`, every credential write is refused, secrets are not lost |
| `setup-done` | the file | the setup runner when setup finishes | a missing marker with a providers file that has sources counts as set up |
| `subtitles.json` | the file, read at start | the subtitle settings screen | defaults are used for this run; the old file is kept as `subtitles.json.bak` on the next save |
| `apps.toml` | the file over the built in catalogue | nothing in the app, edited by hand | ignored with a log line, the built in catalogue is used, never written |

The demo library exists only when the user picks it in the add source list, and in tests that build the app with `App::new`, which holds an in memory book that never touches the disk.

## Recovering sources on the box

Names only, never paste credentials.json:

```
ssh root@<pi> grep -E '^(id|type|name)' /data/tvbench/config/providers.toml
ssh root@<pi> grep -E '^(id|type|name)' /data/tvbench/config/providers.toml.bak
```

To restore the previous version:

```
ssh root@<pi> cp /data/tvbench/config/providers.toml.bak /data/tvbench/config/providers.toml
```

The same works for `credentials.json.bak`. Restart the launcher afterwards.
