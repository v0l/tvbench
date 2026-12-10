#!/bin/bash
# usage: setup-walk.sh <outdir> <tvbench-bin> <vkbd-bin>
# First boot setup driven with remote keys only (virtual keyboard) in a private headless sway.
# Needs TVBENCH_JELLYFIN_URL, _USER, _PASSWORD and TVBENCH_DISCOVERY_TARGET for the real server steps.
out=$1; app=$2; vk=$3
mkdir -p "$out"
rt=$(mktemp -d /tmp/agent-wl.XXXX); chmod 700 $rt
printf 'xwayland disable\noutput HEADLESS-1 resolution %s\ndefault_border none\nfocus_follows_mouse no\n' "${RES:-1920x1080}" > $rt/config
E="env -i HOME=$HOME PATH=$PATH XDG_RUNTIME_DIR=$rt"
GPUENV="VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json"
$E WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 sway -c $rt/config >$rt/sway.log 2>&1 &
sp=$!; sleep 2
mkdir -p $rt/cfg
$E WAYLAND_DISPLAY=wayland-1 $GPUENV TVBENCH_CONFIG_DIR=$rt/cfg TVBENCH_CACHE=$rt/cache TVBENCH_QUALITY=${Q:-high} TVBENCH_SETUP_NETWORK=fake-wifi TVBENCH_DISCOVERY_TARGET=$TVBENCH_DISCOVERY_TARGET TVBENCH_TRACE=debug "$app" >$rt/app.log 2>&1 &
ap=$!; sleep 8
n=0
shot() { n=$((n+1)); $E WAYLAND_DISPLAY=wayland-1 grim "$out/$(printf %02d $n)_$1.png"; }
key() { $E WAYLAND_DISPLAY=wayland-1 "$vk" "$@"; sleep ${KEYWAIT:-0.8}; }
shot wifi_list
key enter; sleep 1; shot wifi_password
key h u n t e r 2; shot wifi_password_typed
key down down down down down; key right right right right enter; sleep 3; shot after_join
sleep 4; shot server_found
code=$(grep -o 'quick connect code [0-9]*' $rt/app.log | tail -1 | awk '{print $4}')
shot quick_connect
echo "code $code"
if [ -n "$code" ]; then
  tok=$(curl -s -X POST "$TVBENCH_JELLYFIN_URL/Users/AuthenticateByName" -H 'Content-Type: application/json' -H 'Authorization: MediaBrowser Client="walk", Device="d", DeviceId="walk", Version="1"' -d "{\"Username\":\"$TVBENCH_JELLYFIN_USER\",\"Pw\":\"$TVBENCH_JELLYFIN_PASSWORD\"}" | grep -o '"AccessToken":"[^"]*"' | cut -d'"' -f4)
  curl -s -X POST "$TVBENCH_JELLYFIN_URL/QuickConnect/Authorize?code=$code" -H "Authorization: MediaBrowser Client=\"walk\", Device=\"d\", DeviceId=\"walk\", Version=\"1\", Token=\"$tok\"" -o /dev/null
fi
sleep 1.2; shot signed_in
sleep 5; shot home
kill $ap $sp 2>/dev/null; sleep 1
cp $rt/app.log "$out/app.log"; cp $rt/cfg/providers.toml "$out/providers.toml" 2>/dev/null
rm -rf $rt
ls -d /tmp/agent-wl.* 2>/dev/null
ls "$out" | wc -l
