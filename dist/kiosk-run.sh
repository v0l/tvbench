#!/bin/bash
# usage: kiosk-run.sh <outdir> <tvbench-bin> <vkbd-bin>
# Runs the launcher the way the box runs it: a kiosk compositor, TVBENCH_KIOSK=1, no pointer.
out=$1; app=$2; vk=$3
mkdir -p "$out"
rt=$(mktemp -d /tmp/agent-wl.XXXX); chmod 700 $rt
sed "s#exec /usr/bin/tvbench#exec $app#" "$(dirname "$0")/sway-kiosk.conf" > $rt/config
printf 'output HEADLESS-1 resolution %s\n' "${RES:-1920x1080}" >> $rt/config
E="env -i HOME=$HOME PATH=$PATH XDG_RUNTIME_DIR=$rt"
GPUENV="VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json"
$E WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 $GPUENV TVBENCH_KIOSK=1 TVBENCH_CACHE=$rt/cache TVBENCH_QUALITY=${Q:-medium} TVBENCH_CONFIG_DIR=${CFG:-/tmp/tvout/cfg} sway -c $rt/config >$rt/sway.log 2>&1 &
sp=$!; sleep 12
SOCK=$(ls $rt/sway-ipc.*.sock | head -1)
shot() { $E WAYLAND_DISPLAY=wayland-1 grim "$out/$1.png"; }
key() { $E WAYLAND_DISPLAY=wayland-1 "$vk" "$@"; sleep 2; }
shot 01_kiosk_home
$E SWAYSOCK=$SOCK swaymsg -t get_tree | grep -oE '"(app_id|fullscreen_mode|cursor)": *("[^"]*"|[0-9a-z]+)' | sort -u > "$out/tree.txt"
$E SWAYSOCK=$SOCK swaymsg -t get_seats | grep -oE '"(name|capabilities)": *[^,]*' | head -4 > "$out/seats.txt"
key down down enter; sleep 1.5; shot 02_kiosk_details
kill $sp 2>/dev/null; sleep 1
rm -rf $rt; ls -d /tmp/agent-wl.* 2>/dev/null
