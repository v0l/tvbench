#!/bin/bash
set -uo pipefail
host=${1:-10.100.6.13}
probe=$(mktemp)
trap 'rm -f "$probe"' EXIT
cat >"$probe" <<'EOF'
uname -m
/lib/libc.so.6 | head -1
od -An -tx1 -N20 /lib/libc.so.6
od -An -tx1 -N20 /lib/ld-linux-aarch64.so.1
grep -E "MemTotal|MemAvailable|CmaTotal" /proc/meminfo
XDG_RUNTIME_DIR=/tmp/xdg WAYLAND_DISPLAY=wayland-0 timeout 8 weston-info | grep -a -E "interface:|name:"
ls /usr/lib | grep -E "^lib(EGL|GLESv2|mali|SDL2-2|wayland-egl|NDL_directmedia|asound|pulse)\.so"
ls /usr/share/vulkan/icd.d
strings /usr/lib/libmali.so.0.46.0 | grep -c -E "^vk[A-Z]"
grep -h '"type"' /media/cryptofs/apps/usr/palm/applications/netflix/appinfo.json
cat /proc/bus/input/devices | grep -E "Name"
exit
EOF
(cat "$probe"; sleep 12) | timeout 40 nc "$host" 23
