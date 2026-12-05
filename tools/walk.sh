#!/usr/bin/env bash
set -uo pipefail
SIZE=${1:?size WxH}
MODE=${2:-password}
OUT=${3:-/tmp/shots1947/walk}
TARGET=${CARGO_TARGET_DIR:?}/debug
URL=127.0.0.1:18096
TAG="${MODE}_${SIZE}"
mkdir -p "$OUT"
rt=$(mktemp -d /tmp/agent-wl.XXXX); chmod 700 "$rt"
cfg=$(mktemp -d /tmp/tvb-walk.XXXX)
W=${SIZE%x*}; H=${SIZE#*x}
W=$(( (W + 3) / 4 * 4 ))
printf 'xwayland disable\noutput HEADLESS-1 resolution %sx%s\ndefault_border none\n' "$W" "$H" > "$rt/config"
E="env -i HOME=$HOME PATH=$PATH XDG_RUNTIME_DIR=$rt"
$E WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 sway -c "$rt/config" >"$rt/sway.log" 2>&1 &
sway_pid=$!
sleep 2
$E WAYLAND_DISPLAY=wayland-1 VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json TVBENCH_KIOSK=1 TVBENCH_TRACE=1 TVBENCH_CONFIG_DIR="$cfg" TVBENCH_SETUP_NETWORK=fake-wired TVBENCH_DISCOVERY_TARGET=127.0.0.1:1 "$TARGET/tvbench" >"$rt/app.log" 2>&1 &
app_pid=$!
n=0
shot() { n=$((n+1)); sleep "${2:-2}"; $E WAYLAND_DISPLAY=wayland-1 grim -t ppm "$rt/s.ppm" 2>>"$rt/grim.log" && python3 -c "import sys;from PIL import Image;Image.open(sys.argv[1]).save(sys.argv[2])" "$rt/s.ppm" "$OUT/$(printf '%02d' $n)_${1}_${TAG}.png"; }
keys() { $E WAYLAND_DISPLAY=wayland-1 "$TARGET/vkbd" "$@" >>"$rt/vkbd.log" 2>&1; }
typ() { local s=$1 a=(); for ((i=0;i<${#s};i++)); do c=${s:i:1}; case $c in .) a+=(dot);; :) a+=(colon);; ' ') a+=(" ");; *) a+=("$c");; esac; done; keys "${a[@]}"; }
submit() { keys down down down down down right right right right enter; }
sleep 6
shot discovery_empty 4
keys down enter
shot address_screen 2
typ "$URL"
shot address_typed 1
submit
shot quick_connect_code 5
if [ "$MODE" = qc ]; then
  for i in $(seq 1 60); do code=$(grep -o 'quick connect code [0-9]*' "$rt/app.log" | tail -n 1 | awk '{print $4}'); [ -n "$code" ] && break; sleep 1; done
  tok=$(cat /tmp/jf1947/token)
  curl -s -o /dev/null -X POST "http://$URL/QuickConnect/Authorize?code=$code" -H "Authorization: MediaBrowser Client=\"walk\", Device=\"d\", DeviceId=\"walk\", Version=\"1\", Token=\"$tok\""
  shot quick_connect_done 3
else
  keys enter
  shot user_name 2
  typ tester
  shot user_name_typed 1
  submit
  shot password 2
  typ testerpw
  shot password_masked 1
  submit
  shot signing_in 3
fi
shot home 14
keys up up
keys wait:700 right enter
shot movies 7
keys wait:600 right right right right enter
shot movie_details 7
keys wait:800 esc wait:1500 esc wait:2500 up up wait:600 right right enter
shot shows 7
keys wait:600 right enter
shot show_30_seasons 7
keys wait:600 down down wait:600 enter
shot season_100_episodes 7
keys wait:800 esc wait:1500 esc wait:1500 esc wait:2500 up up wait:600 left enter
shot search_empty 5
typ "the extraordinarily long and winding chronicle of a lighthouse"
shot search_long_query 8
keys wait:800 esc wait:2500 up up wait:600 right right right right enter
shot settings 7
cp "$rt/app.log" "$OUT/app_${TAG}.log" 2>/dev/null
cp "$rt/grim.log" "$OUT/grim_${TAG}.log" 2>/dev/null
kill $app_pid 2>/dev/null
kill $sway_pid 2>/dev/null
cp "$cfg/providers.toml" "$OUT/providers_${TAG}.toml" 2>/dev/null
rm -rf "$rt" "$cfg"
echo "walk $TAG done: $n shots"
