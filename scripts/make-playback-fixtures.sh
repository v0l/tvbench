#!/usr/bin/env bash
set -eu
src=${TVBENCH_FIXTURES:-/mnt/data/tmp/tvbench-fixtures}
cuts=$src/cuts
mkdir -p "$cuts/bbb_hls"
bbb=$src/src/big_buck_bunny_1080p_h264.mov
tos=$src/src/ToS-4k-1920.mov
[ -f "$bbb" ] || { echo "missing $bbb: unzip big_buck_bunny_1080p_h264.mov from download.blender.org into $src/src" >&2; exit 1; }
[ -f "$tos" ] || { echo "missing $tos: unzip ToS-4k-1920.mov from download.blender.org into $src/src" >&2; exit 1; }
ff="ffmpeg -nostdin -loglevel error -y"

$ff -ss 60 -t 30 -i "$bbb" -map 0:v:0 -map 0:a:0 -c copy -movflags +faststart "$cuts/bbb_h264_1080p_aac.mp4"
$ff -ss 60 -t 30 -i "$bbb" -map 0:v:0 -map 0:a:0 -c:v copy -c:a ac3 -b:a 384k "$cuts/bbb_h264_1080p_ac3.mkv"
$ff -ss 60 -t 30 -i "$bbb" -map 0:v:0 -map 0:a:0 -c:v libx265 -preset ultrafast -crf 24 -pix_fmt yuv420p -tag:v hvc1 -c:a aac -movflags +faststart "$cuts/bbb_hevc8_1080p_aac.mp4"
$ff -ss 120 -t 30 -i "$tos" -map 0:v:0 -map 0:a:0 -c:v libx264 -preset veryfast -crf 20 -vf scale=3840:1600 -pix_fmt yuv420p -c:a copy "$cuts/tos_h264_4k_aac.mp4"
$ff -ss 120 -t 30 -i "$tos" -map 0:v:0 -map 0:a:0 -c:v libx265 -preset ultrafast -crf 24 -vf scale=3840:1600 -pix_fmt yuv420p -c:a ac3 -b:a 384k "$cuts/tos_hevc8_4k_ac3.mkv"
$ff -ss 120 -t 30 -i "$tos" -map 0:v:0 -map 0:a:0 -c:v libx265 -preset ultrafast -crf 24 -vf scale=3840:1600 -pix_fmt yuv420p10le -c:a aac "$cuts/tos_hevc10_4k_aac.mkv"
$ff -i "$cuts/bbb_h264_1080p_aac.mp4" -c copy -f hls -hls_time 6 -hls_playlist_type vod -hls_segment_filename "$cuts/bbb_hls/seg%d.ts" "$cuts/bbb_hls/index.m3u8"
ls -la "$cuts"
