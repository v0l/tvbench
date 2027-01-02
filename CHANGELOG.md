# Changelog

## 0.2.0

Changes since 0.1.3.

### Breaking

- The Buildroot image and RAUC updates are gone. The box OS is Debian with apt. The `tvbench-os` package ships the apt source for apt.v0l.io, and releases build images for the Raspberry Pi 5 and Pi 4.

### Phones

- New phone screens for Home, the library, details, search, live TV, the guide and adding a source.
- Touch controls in the player, pull to refresh, fling scrolling and finger sized guide rows.
- The soft keyboard works on Android, and Android screens keep clear of the system bars and cutouts.

### Playback

- Audio only files play in the player.
- Desktop passes surround sound through and decodes 10 bit video in hardware, without copying frames through the CPU where the GPU allows it.
- Android no longer shows a black or frozen picture, floods audio underruns or ignores the chosen quality.
- Audio keeps its pitch when the playback speed changes, and plays through PipeWire on Linux.
- A warning shows when a display colour ramp tints HDR output.
- Every quality step opens a transcode, and a failed quality switch says why.
- Text subtitles are fetched from Jellyfin and Emby even when the stream drops them. Picture subtitles that cannot be shown are marked unavailable.
- The network speed in the playback info no longer reads eight times too high.
- Playing sound no longer leaves PulseAudio server connections open on Linux.

### Other

- The Problem report viewer page shows a saved report.
- Remote wake is offered only after it has worked, and live connections to the remote are capped.
- ShareBench and Emby are found over Bonjour on iOS.
- Middle click pastes on Linux.
- The app opens the GPU on Windows.
- Settings, outputs, network and display details are read on every platform.
- Built on glasswork 0.4.0 (formerly glass_bench), lumina-video b107c7a and hwmedia fc5b1b6.
