#!/usr/bin/env bash
set -euo pipefail

out="${1:-target/fixtures/resume-25fps.mkv}"
mkdir -p "$(dirname "$out")"

ffmpeg -y -loglevel error \
    -f lavfi -i "testsrc2=size=640x360:rate=25:duration=20" \
    -f lavfi -i "sine=frequency=440:sample_rate=48000:duration=20" \
    -c:v libx264 -pix_fmt yuv420p -g 50 -keyint_min 50 -sc_threshold 0 \
    -c:a ac3 -b:a 192k -ac 2 \
    -shortest "$out"

echo "$out resume at 10 s (a keyframe every 2 s, 25 fps, ac3 stereo)"
