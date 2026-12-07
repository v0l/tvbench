#!/bin/bash
set -uo pipefail
target=${1:-${TVBENCH_BUILD_DIR:-/mnt/data/cargo-target/tvbench-buildroot}/output-pi5/target}
repo=$(cd "$(dirname "$0")/.." && pwd)
overlay=$repo/buildroot/board/tvbench/overlay
fail=0
bad() { echo "check-cec: $*" >&2; fail=1; }

unit=usr/lib/systemd/system/tvbench-cec.service
wants=etc/systemd/system/multi-user.target.wants/tvbench-cec.service

[ -f "$overlay/$unit" ] || bad "overlay lacks $unit"
grep -q '^Type=simple' "$overlay/$unit" 2>/dev/null || bad "$unit is not Type=simple"
grep -q '^Restart=always' "$overlay/$unit" 2>/dev/null || bad "$unit does not restart"
[ -L "$overlay/$wants" ] || bad "overlay lacks the enable symlink $wants"
[ -x "$overlay/usr/libexec/tvbench-boot-diag" ] || bad "overlay lacks an executable tvbench-boot-diag"

[ -d "$target" ] || { echo "check-cec: no target dir $target" >&2; exit 1; }
[ -f "$target/$unit" ] || bad "target lacks $unit"
[ -L "$target/$wants" ] || bad "target lacks the enable symlink $wants"
[ -x "$target/usr/bin/tvbench-cec" ] || bad "target lacks /usr/bin/tvbench-cec (image predates the CEC service?)"
[ -x "$target/usr/bin/cec-ctl" ] || bad "target lacks /usr/bin/cec-ctl"
[ -x "$target/usr/libexec/tvbench-boot-diag" ] || bad "target lacks /usr/libexec/tvbench-boot-diag"
if [ -f "$target/$unit" ] && grep -q '^ExecStart=/usr/bin/tvbench-cec' "$target/$unit"; then :; else bad "target unit does not run /usr/bin/tvbench-cec"; fi

[ "$fail" -eq 0 ] && echo "check-cec: ok"
exit "$fail"
