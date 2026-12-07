#!/bin/bash
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
label=${1:?usage: boot-timeline.sh label [runs]}
runs=${2:-3}
for i in $(seq 1 "$runs"); do
    out=$repo/out/timeline/$label-$i
    BOOT_SECS=${BOOT_SECS:-40} BOOT_ENV="${BOOT_ENV:-TVBENCH_SKIP_SETUP=1}" "$repo/scripts/qemu-boot.sh" "$out" >/dev/null 2>&1 || true
    serial=$out/serial.log
    kernel=$(grep -a -o 'Startup finished in [0-9.]*m\?s (kernel)' "$serial" | head -1 | sed 's/Startup finished in //; s/ (kernel)//')
    init=$(grep -a '^tvbench-timeline: init_start=' "$serial" | head -1 | sed 's/.*init_start=//')
    frame=$(grep -a '^tvbench-timeline: first_frame=' "$serial" | head -1 | sed 's/.*first_frame=//')
    launcher=$(grep -a '^tvbench-timeline: unit=tvbench.service' "$serial" | head -1 | sed 's/.*exec=//')
    echo "$label run $i: kernel=$kernel init_start=$init launcher_exec=$launcher first_frame=$frame"
done
