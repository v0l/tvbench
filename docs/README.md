# Documentation

Each file answers one question and describes what is true now. History is in git and the issue tracker. Hardware results are only in `status.md`.

| Read | When you want to |
|---|---|
| [status.md](status.md) | know what works, and how each thing was checked |
| [duplicates.md](duplicates.md) | see the one definition rule and the blocking duplicate check |
| [ownership.md](ownership.md) | see which tvbench module repeats a job glass_bench, lumina or hwmedia already does, and what to delete first |
| [bug-fixes.md](bug-fixes.md) | fix a bug by class, cover it through a registry and write the report |
| [architecture.md](architecture.md) | understand the crates, the render path, focus and data flow |
| [player.md](player.md) | understand playback, tracks, the overlay and audio output |
| [audio.md](audio.md) | see the audio output list, the ELD, the audio settings and how they reach the player |
| [storage.md](storage.md) | see the two databases, their tables, migrations, the one time import and how a crash is survived |
| [cli.md](cli.md) | use `tvbench config` and `tvbench db` to export, import, read and check the stores |
| [logging.md](logging.md) | find the log file, change its level, read it, ask a user for one, and see what is never written |
| [settings.md](settings.md) | see the Settings categories, the row registry and the key rules |
| [settings-structure.md](settings-structure.md) | see why each Settings row sits in its category and section, and how each row kind looks |
| [hdr.md](hdr.md) | see how HDR10 and HLG are read and tone mapped, and what is not verified |
| [dolby-vision.md](dolby-vision.md) | see which Dolby Vision profiles play through which path, and what real Dolby Vision output would need |
| [providers.md](providers.md) | add a media source, in Rust or as a separate process |
| [source-editor.md](source-editor.md) | see the Add source flow, which rows each kind of source shows and when |
| [metadata.md](metadata.md) | see how TMDB and TheTVDB fill in sources with no metadata, what is sent, and how a match is chosen |
| [live-tv.md](live-tv.md) | see the Live screen, its keys, the EPG model and how the guide is read without stealing the tuner |
| [apps.md](apps.md) | add an entry to the apps row |
| [embedded-views.md](embedded-views.md) | show web content in the UI, or launch a DRM app |
| [build.md](build.md) | see the one build entry point, the target matrix and the image assembly design |
| [image.md](image.md) | build, flash and check the Pi 5 image |
| [art-size.md](art-size.md) | how big each picture is decoded, and where the limits come from |
| [display.md](display.md) | see how a frame reaches the TV on split render and display GPUs, and the measured cost |
| [debian-os.md](debian-os.md) | build the Raspberry Pi OS based image, the packages and the apt repository, and read the parity list |
| [os-feature.md](os-feature.md) | see what the off by default `os` feature gates, and how the packages and the image use it |
| [webos.md](webos.md) | see what an LG webOS TV lets a native app do and how tvbench would be packaged for it |
| [webos-play.md](webos-play.md) | see how video and audio play through the TV's own decoder on webOS |
| [webos-tuner.md](webos-tuner.md) | see whether tvbench can use an LG TV's built in tuner, and the SAT>IP plan for the TV |
| [release.md](release.md) | see the release workflow, the webOS update path and the Homebrew Channel manifest |
| [ios.md](ios.md) | build tvbench for the iPad simulator and device, and see what was checked |
| [updates.md](updates.md) | understand A/B slots, signing and rollback, and install a bundle |
| [boot.md](boot.md) | see what runs at boot, measure it, and read the crash evidence |
| [remote.md](remote.md) | use or secure the phone remote |
| [input.md](input.md) | see which source owns keyboard input and text |
| [ui-guide.md](ui-guide.md) | change or add a screen: the rules, the checklist and where each shared part lives |
| [ui-audit.md](ui-audit.md) | see where scroll, focus, Back, text input, pointer and the components are implemented and how the copies differ |
| [navigation.md](navigation.md) | see the screen tree, the menu region and the key rules |
| [network.md](network.md) | see how the network is watched, how Settings changes it, when sources retry and what the reason texts say |
| [privacy.md](privacy.md) | see what the box sends over the network |
| [benchmark.md](benchmark.md) | run the benchmark on the box, pull the files and read or compare them |
| [perf.md](perf.md) | measure the Pi 5 frame times per quality level and read the table |
| [playback-fixtures.md](playback-fixtures.md) | get the test films, cut them and run the playback conformance suite |
| [decode.md](decode.md) | see the Pi decode path, the converter thread measurements and the 4K ceiling |
| [video.md](video.md) | see how interlaced video is detected and deinterlaced on the GPU |
| [testing.md](testing.md) | run the tests, write a layout test, make screenshots |
| [sync-time.md](sync-time.md) | measure the time from play to synced picture after a resume |
| [development.md](development.md) | get started on the code |
| [glass-bench.md](glass-bench.md) | see where the glass_bench UI crates live, how to bump them, its Theme and features |
| [decisions.md](decisions.md) | see why the platform looks the way it does |
