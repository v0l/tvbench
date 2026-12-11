#!/usr/bin/env bash
set -eu
out=${1:-/tmp/tvbench-pitch}
mkdir -p "$out"
ff="ffmpeg -nostdin -loglevel error -y"
tones=""
for hz in 262 330 392 523 659 784; do
    tones="$tones -f lavfi -t 5 -i sine=frequency=$hz:sample_rate=48000"
done
$ff $tones \
    -f lavfi -t 30 -i testsrc2=size=1280x720:rate=25 \
    -filter_complex "[0:a][1:a][2:a][3:a][4:a][5:a]concat=n=6:v=0:a=1[a]" \
    -map 6:v -map "[a]" -c:v libx264 -preset veryfast -pix_fmt yuv420p -g 50 \
    -c:a aac -b:a 128k -ac 2 -movflags +faststart "$out/pitch_30s_h264_aac.mp4"
ls -la "$out/pitch_30s_h264_aac.mp4"
$ff -f lavfi -t 120 -i "color=c=black:size=1920x1080:rate=25,drawbox=c=white:t=fill:enable='lt(mod(t\,1)\,0.04)'" \
    -f lavfi -t 120 -i "sine=frequency=1000:sample_rate=48000,volume='if(lt(mod(t\,1)\,0.04)\,1\,0)':eval=frame" \
    -c:v libx264 -preset veryfast -pix_fmt yuv420p -flags +ildct+ilme -x264-params tff=1 -g 25 -b:v 6M \
    -c:a mp2 -b:a 192k -ac 2 "$out/flash_beep_120s_1080i_h264_mp2.mkv"
ls -la "$out/flash_beep_120s_1080i_h264_mp2.mkv"
echo "serve:  python3 -m http.server 8766 --bind 10.100.2.34 --directory $out"
echo "TV:     echo '30 url http://10.100.2.34:8766/pitch_30s_h264_aac.mp4' > /media/developer/tvbench/config/autoplay.txt"
