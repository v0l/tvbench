#!/usr/bin/env bash
set -uo pipefail
SIZE=${1:?size WxH}
MODE=${2:?password|qc}
OUT=${3:-/tmp/s1950/setup}
TARGET=${CARGO_TARGET_DIR:?}/debug
URL=127.0.0.1:18096
TAG="${MODE}_${SIZE}"
H=${SIZE#*x}
rt=$(mktemp -d /tmp/agent-wl.XXXX); chmod 700 "$rt"
cfg=$(mktemp -d /tmp/tvb-su.XXXX)
W=${SIZE%x*}
mkdir -p "$OUT/$TAG"
printf 'xwayland disable\noutput HEADLESS-1 resolution %sx%s\ndefault_border none\n' "$W" "$H" > "$rt/config"
E="env -i HOME=$HOME PATH=$PATH XDG_RUNTIME_DIR=$rt"
$E WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 sway -c "$rt/config" >"$rt/sway.log" 2>&1 &
sway_pid=$!
for _ in $(seq 1 50); do [ -S "$rt/wayland-1" ] && break; sleep 0.1; done
$E WAYLAND_DISPLAY=wayland-1 VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json LIBGL_ALWAYS_SOFTWARE=1 TVBENCH_TRACE=1 TVBENCH_CONFIG_DIR="$cfg" TVBENCH_SETUP_NETWORK=fake-wired TVBENCH_DISCOVERY_TARGET=127.0.0.1:1 "$TARGET/tvbench" >"$OUT/$TAG/app.log" 2>&1 &
app=$!
k=$(awk -v h="$H" 'BEGIN{printf "%.4f", h/1080}')
inp() { $E WAYLAND_DISPLAY=wayland-1 ~/.agents/bin/hsway-input --size ${W}x${H} "$@" >>"$OUT/$TAG/input.log" 2>&1; }
at() { inp move $(awk -v k=$k -v x=$1 'BEGIN{printf "%d", x*k}') $(awk -v k=$k -v y=$2 'BEGIN{printf "%d", y*k}'); }
click() { at $1 $2; sleep 0.4; inp click; sleep 0.6; }
n=0
shot() { n=$((n+1)); sleep "${2:-1.5}"; $E WAYLAND_DISPLAY=wayland-1 grim "$OUT/$TAG/$(printf '%02d' $n)_$1.png"; }
sleep 8
shot no_server
at 1300 351; shot hover_enter_address 1
click 1300 351
shot address_screen 2
inp type $URL
shot address_typed 1
click 1032 918
shot signin_choice 5
if [ "$MODE" = qc ]; then
  for i in $(seq 1 30); do code=$(grep -o 'quick connect code [0-9]*' "$OUT/$TAG/app.log" | tail -n 1 | awk '{print $4}'); [ -n "$code" ] && break; sleep 1; done
  tok=$(cat /tmp/jf1950/token)
  curl -s -o /dev/null -X POST "http://$URL/QuickConnect/Authorize?code=$code" -H "Authorization: MediaBrowser Client=\"walk\", Device=\"d\", DeviceId=\"walk\", Version=\"1\", Token=\"$tok\""
  shot approved 3
else
  click 1300 655
  shot user_name_screen 2
  inp type tester
  shot user_name_typed 1
  click 1032 918
  shot password_screen 2
  inp type testerpw
  shot password_masked 1
  click 360 918
  shot password_shown 1
  click 360 918
  click 1032 918
  shot signing_in 3
fi
shot after 6
kill $app; sleep 1; kill $sway_pid; rm -rf "$rt" "$cfg"
