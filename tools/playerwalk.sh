#!/usr/bin/env bash
set -uo pipefail
SIZE=${1:?size WxH}
OUT=${2:-/tmp/shots1948/walk}
SINK=${3:-tvb1948}
TARGET=${CARGO_TARGET_DIR:?}/debug
URL=${TVBENCH_WALK_URL:-http://127.0.0.1:18097}
TOKEN=${TVBENCH_WALK_TOKEN:?}
UID_=${TVBENCH_WALK_USERID:?}
MOVIE=${TVBENCH_WALK_MOVIE:?}
EPS=${TVBENCH_WALK_EPISODES:?}
TAG="${SIZE}"
mkdir -p "$OUT"
rt=$(mktemp -d /tmp/agent-wl.XXXX); chmod 700 "$rt"
cfg=$(mktemp -d /tmp/tvb-walk.XXXX)
printf '[[provider]]\nid = "jellyfin"\ntype = "jellyfin"\nenabled = true\nname = "Test Jellyfin"\nurl = "%s"\ncredentials = "jellyfin"\n' "$URL" > "$cfg/providers.toml"
printf '{"jellyfin":"%s:%s"}' "$UID_" "$TOKEN" > "$cfg/credentials.json"
AUTH="Authorization: MediaBrowser Token=\"$TOKEN\""
for id in $MOVIE $EPS; do curl -s -o /dev/null -X DELETE "$URL/Users/$UID_/PlayedItems/$id" -H "$AUTH"; done
W=${SIZE%x*}; H=${SIZE#*x}
W=$(( (W + 3) / 4 * 4 ))
printf 'xwayland disable\noutput HEADLESS-1 resolution %sx%s\ndefault_border none\n' "$W" "$H" > "$rt/config"
E="env -i HOME=$HOME PATH=$PATH XDG_RUNTIME_DIR=$rt"
$E WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 sway -c "$rt/config" >"$rt/sway.log" 2>&1 &
sway_pid=$!
sleep 2
$E WAYLAND_DISPLAY=wayland-1 VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json TVBENCH_KIOSK=1 TVBENCH_TRACE=1 TVBENCH_CONFIG_DIR="$cfg" PULSE_SERVER=unix:/run/user/$(id -u)/pulse/native PULSE_SINK=$SINK EGUI_VID_PULSE_AUDIO=1 "$TARGET/tvbench" >"$rt/app.log" 2>&1 &
app_pid=$!
n=0
shot() { n=$((n+1)); sleep "${2:-1}"; f="$OUT/$(printf '%02d' $n)_${1}_${TAG}.png"; $E WAYLAND_DISPLAY=wayland-1 grim -t ppm "$rt/s.ppm" 2>>"$rt/grim.log" && python3 -c "import sys;from PIL import Image;Image.open(sys.argv[1]).save(sys.argv[2])" "$rt/s.ppm" "$f"; echo "shot $n $1: picture=$(pic_time "$f" 2>/dev/null) | $(lastplayer | cut -c1-175)"; }
keys() { $E WAYLAND_DISPLAY=wayland-1 "$TARGET/vkbd" "$@" >>"$rt/vkbd.log" 2>&1; }
mouse() { env -i XDG_RUNTIME_DIR=$rt WAYLAND_DISPLAY=wayland-1 PATH=$PATH "$HOME/.agents/bin/hsway-input" --size "${W}x${H}" "$@" >>"$rt/mouse.log" 2>&1; }
lastplayer() { grep '^player ' "$rt/app.log" | tail -n 1; }
curfocus() { lastplayer | sed -n 's/.*focus=\([A-Za-z]*([A-Za-z0-9, ]*)\|[A-Za-z]*\) .*/\1/p'; }
field() { lastplayer | sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }
waitlog() { for i in $(seq 1 ${2:-60}); do grep -qE "$1" "$rt/app.log" && return 0; sleep 1; done; echo "TIMEOUT waiting for $1"; return 1; }
waitplayer() { for i in $(seq 1 ${2:-60}); do lastplayer | grep -qE "$1" && return 0; sleep 1; done; echo "TIMEOUT waiting for player state $1, got $(lastplayer | cut -c1-150)"; return 1; }
go() { local re=$1; shift; for t in 1 2 3; do keys wait:400 "$@"; for i in $(seq 1 24); do lastplayer | grep -qE "$re" && return 0; sleep 0.5; done; done; echo "MISS $re got: $(lastplayer | cut -c1-150)"; return 1; }
bar() { for t in 1 2 3 4 5 6 7 8; do curfocus | grep -q '^Bar(' && return 0; before=$(curfocus); if echo "$before" | grep -q '^Menu'; then keys wait:300 esc; elif echo "$before" | grep -q '^Seek'; then keys wait:300 down; else keys wait:300 up; fi; for i in $(seq 1 16); do [ "$(curfocus)" != "$before" ] && break; sleep 0.4; done; done; curfocus | grep -q '^Bar(' && return 0; echo "MISS bar got $(curfocus)"; return 1; }
chip() { bar || return 1; for t in $(seq 1 24); do cur=$(curfocus | sed -n 's/^Bar(\([0-9]*\))/\1/p'); [ "$cur" = "$1" ] && return 0; [ -z "$cur" ] && { bar || return 1; continue; }; before=$(curfocus); keys wait:250 right; for i in $(seq 1 20); do [ "$(curfocus)" != "$before" ] && break; sleep 0.4; done; done; echo "MISS chip $1 got $(curfocus)"; return 1; }
menu_item() { for t in $(seq 1 12); do cur=$(curfocus | sed -n 's/^Menu([A-Za-z]*, \([0-9]*\))/\1/p'); [ "$cur" = "$1" ] && return 0; [ -z "$cur" ] && return 1; before=$(curfocus); keys wait:250 down; for i in $(seq 1 20); do [ "$(curfocus)" != "$before" ] && break; sleep 0.4; done; done; echo "MISS item $1 got $(curfocus)"; return 1; }
open_menu() { for a in 1 2 3 4; do chip $1 || return 1; keys wait:300 enter; for i in $(seq 1 12); do curfocus | grep -q '^Menu' && return 0; sleep 0.5; done; done; echo "MISS menu got $(curfocus)"; return 1; }
server_state() { curl -s "$URL/Users/$UID_/Items/$1" -H "$AUTH" | python3 -c "import json,sys;d=json.load(sys.stdin);u=d['UserData'];print(d['Name'],'| resume ticks',u.get('PlaybackPositionTicks'),'= secs',u.get('PlaybackPositionTicks',0)/1e7,'| Played',u.get('Played'),'| PlayCount',u.get('PlayCount'))"; }
pic_time() { python3 - "$1" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("L")
w, h = im.size
sx, sy = w / 1280.0, h / 720.0
vw, vh = 1280.0, 720.0
fit = min(w / vw, h / vh)
ox, oy = (w - vw * fit) / 2, (h - vh * fit) / 2
n = 0
for bit in range(16):
    x = int(ox + (bit * 40 + 20) * fit)
    y = int(oy + (60 + 20) * fit)
    if im.getpixel((x, y)) > 128:
        n |= 1 << bit
print("%.2f" % (n / 25.0))
PY
}
. "${WALK_STEPS:?}"
cp "$rt/app.log" "$OUT/app_${TAG}.log" 2>/dev/null
cp "$rt/mouse.log" "$OUT/mouse_${TAG}.log" 2>/dev/null
kill $app_pid 2>/dev/null
kill $sway_pid 2>/dev/null
rm -rf "$rt" "$cfg"
echo "walk $TAG done: $n shots"
