#!/usr/bin/env bash
set -uo pipefail
TARGET=${CARGO_TARGET_DIR:?}/debug
OUT=${1:-/tmp/s1950/clip}
mkdir -p "$OUT"
rt=$(mktemp -d /tmp/agent-wl.XXXX); chmod 700 "$rt"
cfg=$(mktemp -d /tmp/tvb-clip.XXXX)
printf 'xwayland disable\noutput HEADLESS-1 resolution 1366x768\ndefault_border none\n' > "$rt/config"
E="env -i HOME=$HOME PATH=$PATH XDG_RUNTIME_DIR=$rt"
$E WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 sway -c "$rt/config" >"$rt/sway.log" 2>&1 &
sway_pid=$!
for _ in $(seq 1 50); do [ -S "$rt/wayland-1" ] && break; sleep 0.1; done
$E WAYLAND_DISPLAY=wayland-1 VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json LIBGL_ALWAYS_SOFTWARE=1 TVBENCH_SKIP_SETUP=1 TVBENCH_CONFIG_DIR="$cfg" "$TARGET/tvbench" >"$OUT/app.log" 2>&1 &
app=$!
sleep 7
shot() { $E WAYLAND_DISPLAY=wayland-1 grim "$OUT/$1.png"; }
keys() { $E WAYLAND_DISPLAY=wayland-1 "$TARGET/vkbd" "$@" >>"$OUT/vkbd.log" 2>&1; }
keys slash
sleep 1
printf 'caf\xc3\xa9 \xe5\x8d\x83\xe3\x81\xa8\xe5\x8d\x83\xe5\xb0\x8b \xf0\x9f\x8d\xa3' | $E WAYLAND_DISPLAY=wayland-1 wl-copy
sleep 1
keys ctrl+v
sleep 2
shot 01_pasted
printf 'x' | $E WAYLAND_DISPLAY=wayland-1 wl-copy
sleep 1
keys ctrl+a ctrl+c
sleep 1
$E WAYLAND_DISPLAY=wayland-1 wl-paste -n > "$OUT/pasted.txt"
printf 'caf\xc3\xa9 \xe5\x8d\x83\xe3\x81\xa8\xe5\x8d\x83\xe5\xb0\x8b \xf0\x9f\x8d\xa3' > "$OUT/expected.txt"
cmp "$OUT/pasted.txt" "$OUT/expected.txt" && echo ROUNDTRIP_OK || echo ROUNDTRIP_DIFF
$E WAYLAND_DISPLAY=wayland-1 wl-paste -l
grep -i "clip\|panic" "$OUT/app.log" | head
kill $app; sleep 1; kill $sway_pid; rm -rf "$rt" "$cfg"
