#!/bin/bash
# usage: remote-walk.sh <outdir> <tvbench-bin> <vkbd-bin>
# Drives the real binary with remote keys only (virtual keyboard) in a private headless sway.
out=$1; app=$2; vk=$3
mkdir -p "$out"
rt=$(mktemp -d /tmp/agent-wl.XXXX); chmod 700 $rt
printf 'xwayland disable\noutput HEADLESS-1 resolution %s\ndefault_border none\nfocus_follows_mouse no\n' "${RES:-1920x1080}" > $rt/config
E="env -i HOME=$HOME PATH=$PATH XDG_RUNTIME_DIR=$rt"
GPUENV="VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json"
$E WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 sway -c $rt/config >$rt/sway.log 2>&1 &
sp=$!; sleep 2
$E WAYLAND_DISPLAY=wayland-1 $GPUENV TVBENCH_CACHE=$rt/cache TVBENCH_QUALITY=${Q:-high} TVBENCH_SCREENSAVER_SECS=${SAVER:-25} "$app" >$rt/app.log 2>&1 &
ap=$!; sleep 10
n=0
shot() { n=$((n+1)); $E WAYLAND_DISPLAY=wayland-1 grim "$out/$(printf %02d $n)_$1.png"; }
key() { $E WAYLAND_DISPLAY=wayland-1 "$vk" "$@"; sleep ${KEYWAIT:-1.6}; }
home() { key esc; sleep 1.2; key esc; sleep 1.2; key esc; sleep ${HOMEWAIT:-4}; }
tab() { key up up up up up up; for i in $(seq 1 $1); do key right; done; key enter; sleep ${TABWAIT:-5}; }
shot home
key down down; shot home_row_focus
key right right; shot home_focus_moved
key down down; shot home_lower_rows
key up up up up; shot home_back_to_top
key enter; sleep 3; shot details
key right right; shot details_buttons
home; shot back_on_home
key up up up up up up; key left; shot tab_search_focused
key enter; sleep 2; shot search_empty
key l i g h; sleep 2.5; shot search_typed
key z z z; sleep 2.5; shot search_no_match
home
tab 1; shot movies
key down right right; shot movies_focus
key enter; sleep 3; shot movie_details
home
tab 2; shot shows
key up; key right right enter; sleep 2.5; shot shows_anime_filter
key down enter; sleep 3; shot anime_details
key down right right right; shot anime_episodes
home
tab 3; shot library
home
tab 4; shot settings
key down down down enter; sleep 1.5; shot settings_high_contrast_on
home
shot home_high_contrast
tab 4
key down down down enter; sleep 1.5; shot settings_high_contrast_off
home
sleep ${SAVER:-25}; sleep 4; shot screensaver
key right; sleep 2; shot woke
kill $ap $sp 2>/dev/null; sleep 1
cp $rt/app.log "$out/app.log"; cp $rt/sway.log "$out/sway.log"
rm -rf $rt
ls -d /tmp/agent-wl.* 2>/dev/null
ls "$out" | wc -l
