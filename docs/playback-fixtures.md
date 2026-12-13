# Playback fixtures

The playback conformance suite plays cuts of two freely licensed films through the real player and judges the player's own counters. The films and the cuts are never committed. They live in a folder named by `TVBENCH_FIXTURES` (default `/mnt/data/tmp/tvbench-fixtures` on the build host, `/var/lib/tvbench/fixtures` on the Pi).

## Sources and licence

| Film | Source | Licence | File sha256 |
|---|---|---|---|
| Big Buck Bunny 1080p H.264 | https://download.blender.org/peach/bigbuckbunny_movies/big_buck_bunny_1080p_h264.mov.zip | CC BY 3.0 | `dc2146a2b1172def56730143ad80cd1825b7fad15f1fc9c23a4e7d01a741ac11` (the unzipped .mov) |
| Tears of Steel 4K | https://download.blender.org/demo/movies/ToS/ToS-4k-1920.mov.zip | CC BY 3.0 | `bd2b5bc6c16d4085034f47ef7e4b3938afe86b4eec4ac3cf2685367d3b0b23b0` (the unzipped .mov) |

The zip files have the sha256 `402d6625f614631627d518b931865c9c4aefbbf3b75ed0494672e77ff510666d` (Big Buck Bunny) and `58f2dd086aeefe110b10a6d9d7529faa68cf6ec3035eb2410036b1e7896f426a` (Tears of Steel).

Credit lines required by the licence:

- Big Buck Bunny: (c) copyright Blender Foundation | www.bigbuckbunny.org
- Tears of Steel: (CC) Blender Foundation | mango.blender.org

Put the two unzipped files in `$TVBENCH_FIXTURES/src/`.

## Cuts

`scripts/make-playback-fixtures.sh` writes 30 second cuts to `$TVBENCH_FIXTURES/cuts` with ffmpeg. Official Blender sources only carry H.264, so every HEVC cut is a transcode with libx265 made for this suite.

| Cut | Video | Audio | Container | How it was made |
|---|---|---|---|---|
| `bbb_h264_1080p_aac.mp4` | H.264 8 bit 1920x1080 | AAC 5.1 | MP4 | stream copy |
| `bbb_h264_1080p_ac3.mkv` | H.264 8 bit 1920x1080 | AC3 | MKV | video copy, audio transcoded |
| `bbb_hevc8_1080p_aac.mp4` | HEVC 8 bit 1920x1080 | AAC | MP4 | transcode |
| `tos_h264_4k_aac.mp4` | H.264 8 bit 3840x1600 | AAC | MP4 | scaled up from the 1920 master, transcode |
| `tos_hevc8_4k_ac3.mkv` | HEVC 8 bit 3840x1600 | AC3 | MKV | scaled up, transcode |
| `tos_hevc10_4k_aac.mkv` | HEVC 10 bit 3840x1600 | AAC | MKV | scaled up, transcode |
| `bbb_hls/index.m3u8` | H.264 8 bit 1920x1080 | AAC | HLS, 6 s segments | stream copy |

The Tears of Steel master is 1920x800, so the 4K cuts are scaled up. They exercise the decoder and the pixel path at 4K, not picture quality.

## What the suite asserts

`tvbench-bench conformance DIR...` reads the result of each run and prints one row per cut: cut, decoder, hardware flag, source fps, decoded fps, dropped percent, decoded and dropped frame counts and a verdict. A row fails when:

- the run recorded `player_error` or `player_stalled`
- no frame was decoded, or the decoder name was not recorded
- the player counted any dropped frame (the summed `PlayerFrame.dropped` counter, estimated from presentation timestamp gaps above 1.5 frames)

The exit code is non zero when any row fails.

## Run it

On the build host, headless on software Vulkan, every codec and container:

```bash
scripts/make-playback-fixtures.sh
cargo nextest run -p tv-app --test desktop playback_suite::
cargo nextest run -P slow --run-ignored only -p tv-app --test desktop playback_suite::
```

The first line checks that every cut plays on a software decoder. The second runs the source rate check (which needs an idle machine) and the real GPU decoder check on GPU 1. The tests skip when the cuts are missing. On the Pi, from the build host:

```bash
scripts/pi-playback-suite.sh <pi>
TVBENCH_SUITE_MODE=window scripts/pi-playback-suite.sh <pi>
```

The script stops `tvbench.service`, plays each cut with the `conformance` scenario, prints the table from `tvbench-bench conformance`, starts the service again and exits non zero on a failing row. Headless mode needs no display. Window mode runs under cage and needs a connected display. `TVBENCH_BIN` and `TVBENCH_BENCH_BIN` point at other binaries, `TVBENCH_SUITE_SECS` sets the play time, default 20.
