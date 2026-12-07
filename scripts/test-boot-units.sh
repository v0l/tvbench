#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
overlay=$repo/buildroot/board/tvbench/overlay
pi5=$repo/buildroot/board/tvbench/pi5
fail=0
bad() { echo "test-boot-units: $*" >&2; fail=1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

for f in "$pi5"/cmdline-a.txt "$pi5"/cmdline-b.txt; do
    for word in quiet systemd.show_status=0; do
        grep -qw -- "$word" "$f" && bad "$(basename "$f") still has $word"
    done
    grep -qw 'loglevel=4' "$f" || bad "$(basename "$f") lacks loglevel=4"
done

for u in "$overlay"/usr/lib/systemd/system/*.service "$pi5"/overlay/usr/lib/systemd/system/*.service; do
    grep -nE '^(FailureAction|StartLimitAction|SuccessAction|OnFailure)=' "$u" | grep -v 'OnFailure=$' | grep -qE 'reboot|poweroff|halt' &&
        bad "$(basename "$u") reboots the box when it fails"
done
grep -qE '^RuntimeWatchdogSec=' "$pi5/overlay/etc/systemd/system.conf.d/watchdog.conf" || bad "no RuntimeWatchdogSec"
grep -rqE '^(DefaultStartLimitAction|CrashAction)=' "$pi5/overlay/etc/systemd/system.conf.d" "$overlay/etc/systemd" 2>/dev/null &&
    bad "system.conf sets an action that reboots on a crash loop"

[ -x "$overlay/usr/libexec/tvbench-display-check" ] || bad "tvbench-display-check is not executable"
[ -L "$overlay/etc/systemd/system/multi-user.target.wants/tvbench-display-check.service" ] || bad "tvbench-display-check is not enabled"

printf '20.00 10.00\n' > "$work/uptime"
cat > "$work/dmesg" <<'E'
#!/bin/bash
echo "[ 7.9] macb ethernet up"
echo "[ 8.1] vc4: probe failed"
E
cat > "$work/modprobe" <<'E'
#!/bin/bash
echo "modprobe: ERROR: could not insert 'vc4': Exec format error"
E
chmod +x "$work/dmesg" "$work/modprobe"
run_check() {
    TVBENCH_DRI_GLOB="$work/dri/card*" TVBENCH_DISPLAY_CHECK_TTY="$work/tty" TVBENCH_UPTIME_FILE="$work/uptime" \
        TVBENCH_DMESG_CMD="$work/dmesg" TVBENCH_MODPROBE_CMD="$work/modprobe" TVBENCH_DISPLAY_CHECK_SECS=15 \
        "$overlay/usr/libexec/tvbench-display-check" 2>"$work/stderr"
}
: > "$work/tty"
run_check; rc=$?
[ "$rc" = 0 ] || bad "display check exited $rc, it must never fail the boot"
grep -q 'could not insert' "$work/tty" || bad "reason not printed on the tty"
grep -q 'vc4: probe failed' "$work/tty" || bad "dmesg vc4 line not printed on the tty"
grep -q 'no /dev/dri/card' "$work/stderr" || bad "reason not printed to the journal"
[ "$(grep -c 'tvbench-display-check:' "$work/tty")" = 1 ] || bad "reason is not one line"

mkdir -p "$work/dri"; : > "$work/dri/card0"; : > "$work/tty"
run_check
[ ! -s "$work/tty" ] || bad "message printed although a card exists"

[ "$fail" = 0 ] && echo "test-boot-units: ok"
exit "$fail"
