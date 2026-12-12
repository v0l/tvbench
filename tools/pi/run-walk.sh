#!/usr/bin/env bash
set -euo pipefail
bin=${1:?binary}
cfg=${2:?config dir to copy, or empty for a fresh one}
log=${3:-/tmp/walk.log}
work=/tmp/walkcfg
rm -rf "$work"
mkdir -p "$work"
if [ "$cfg" != empty ]; then
    cp -a "$cfg"/. "$work"/
fi
chown -R tvbench:tvbench "$work"
rm -rf /tmp/stills
mkdir -p /tmp/stills
chown tvbench:tvbench /tmp/stills
chmod 755 "$bin"
: > "$log"
chmod 666 "$log"
systemctl stop tvbench
systemctl stop tvbench-walk 2> /dev/null || true
systemctl reset-failed tvbench-walk 2> /dev/null || true
systemctl reset-failed tvbench 2> /dev/null || true
systemd-run --unit=tvbench-walk --collect \
    -p User=tvbench -p Group=tvbench -p SupplementaryGroups="video input render audio" \
    -p TTYPath=/dev/tty1 -p TTYReset=yes -p TTYVHangup=yes -p TTYVTDisallocate=yes -p StandardInput=tty-fail \
    -p StandardOutput=file:"$log" -p StandardError=file:"$log" \
    -p RuntimeDirectory=tvbench-walk \
    -E XDG_RUNTIME_DIR=/run/tvbench-walk -E XDG_SESSION_TYPE=wayland -E LIBSEAT_BACKEND=seatd \
    -E HOME=/var/lib/tvbench -E TVBENCH_KIOSK=1 -E TVBENCH_QUALITY=auto \
    -E TVBENCH_CONFIG_DIR="$work" -E TVBENCH_CACHE=/var/lib/tvbench/cache \
    -E TVBENCH_DIAG_DIR=/tmp/walkdiag -E TVBENCH_STILL_DIR=/tmp/stills -E TVBENCH_DISPLAY=direct -E TVBENCH_TRACE=1 \
    -E RUST_LOG=info -E TVBENCH_FIRST_FRAME=/tmp/walk-first-frame \
    "$bin"
