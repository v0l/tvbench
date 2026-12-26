#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
overlay=$repo/buildroot/board/tvbench/overlay
pi5=$repo/buildroot/board/tvbench/pi5
fail=0
bad() { echo "test-boot-units: $*" >&2; fail=1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cmdline_conf=$repo/scripts/boot-cmdline.conf
[ -f "$cmdline_conf" ] || bad "scripts/boot-cmdline.conf is missing"
for f in "$pi5"/cmdline-a.txt "$pi5"/cmdline-b.txt; do
    while read -r verb word; do
        case $verb in
            add) grep -qw -- "$word" "$f" || bad "$(basename "$f") lacks $word from boot-cmdline.conf" ;;
            drop) grep -qw -- "$word" "$f" && bad "$(basename "$f") still has $word, which boot-cmdline.conf drops" ;;
        esac
    done < "$cmdline_conf"
done
for b in build-debian-image.sh build-rpi-image.sh; do
    grep -q 'board_cmdline_apply\|board_apply' "$repo/scripts/$b" || bad "$b does not take the kernel command line from boot-cmdline.conf"
done
grep -q '^drop console=tty1$' "$cmdline_conf" || bad "console=tty1 stays on the command line, so /dev/console, systemd status and printk draw on the screen"

scan_screen_unit() {
    local u=$1 n=$2
    grep -qE '^Standard(Output|Error)=.*(console|tty|kmsg)' "$u" && bad "$n writes its output to the console or a tty, which is the screen"
    grep -qE '^TTY(Reset|VHangup|VTDisallocate)=(yes|true|1|on)' "$u" && bad "$n resets, hangs up or deallocates a tty under the splash"
}
map_paths_def=$(sed -n '/^map_paths() {/,/^}/p' "$repo/scripts/build-deb.sh")
[ -n "$map_paths_def" ] || bad "build-deb.sh has no map_paths to derive the deb units from"
eval "$map_paths_def"
mapfile -t screen_units < <(git -C "$repo" ls-files '*.service' | sed "s#^#$repo/#")
[ "${#screen_units[@]}" -gt 0 ] || bad "no tracked .service files found"
for u in "${screen_units[@]}"; do
    scan_screen_unit "$u" "${u#"$repo"/}"
    mapped=$work/mapped-$(basename "$u")
    map_paths < "$u" > "$mapped"
    scan_screen_unit "$mapped" "${u#"$repo"/} as the deb emits it"
done
grep -q 'tvbench.service' "$repo/scripts/build-deb.sh" || bad "build-deb.sh no longer ships tvbench.service"
grep -rqE 'TTY(Reset|VHangup|VTDisallocate)=(yes|true)' "$repo/tools" && bad "a tool under tools/ resets, hangs up or deallocates tty1"
for getty in $(grep -hoE 'getty@tty[0-9]+\.service' "$overlay"/usr/lib/systemd/system/*.service | sort -u); do
    grep -q "$getty" "$repo/buildroot/board/tvbench/post-build.sh" || bad "post-build.sh does not mask $getty, which clears the tty before the launcher"
    grep -q "$getty" "$repo/scripts/build-debian-image.sh" || bad "build-debian-image.sh does not mask $getty"
    grep -q "$getty" "$repo/scripts/build-rpi-image.sh" || bad "build-rpi-image.sh does not mask $getty"
done
for h in "$overlay"/usr/libexec/*; do
    grep -qE '>[[:space:]]*"?\$(tty|\{tty)|> */dev/(tty|console)' "$h" && ! grep -q 'tvbench-splash' "$h" && bad "$(basename "$h") prints on a tty without releasing the splash"
done

for u in "$overlay"/usr/lib/systemd/system/*.service "$pi5"/overlay/usr/lib/systemd/system/*.service; do
    grep -nE '^(FailureAction|StartLimitAction|SuccessAction|OnFailure)=' "$u" | grep -v 'OnFailure=$' | grep -qE 'reboot|poweroff|halt' &&
        bad "$(basename "$u") reboots the box when it fails"
done
splash=$overlay/usr/lib/systemd/system/tvbench-splash.service
[ -f "$splash" ] || bad "tvbench-splash.service is missing"
grep -q '^Before=sysinit.target$' "$splash" || bad "the splash is not ordered before sysinit.target"
grep -q '^ExecStart=/usr/bin/tvbench-splash show$' "$splash" || bad "the splash unit does not run tvbench-splash show"
grep -qE '^Standard(Output|Error)=.*console' "$splash" && bad "the splash unit writes its own log to the console it covers"
grep -q '^Environment=TVBENCH_LOG=info$' "$splash" || bad "the splash unit does not log at info, so its exit reason is lost"
launcher=$overlay/usr/lib/systemd/system/tvbench.service
grep -q '^TTYVHangup=yes$' "$launcher" && ! grep -q 'O_NOCTTY' "$repo/crates/tv-app/src/splash.rs" && bad "the launcher hangs up tty1 while the splash opens it as a controlling terminal"
grep -q 'SIGHUP' "$repo/crates/tv-app/src/splash.rs" || bad "the splash does not ignore SIGHUP from the launcher tty hangup"
grep -q '^ExecStartPre=+/usr/bin/rm -f /run/tvbench/first-frame$' "$launcher" || bad "a stale first-frame marker would end the restarted splash at once"
grep -q '^ExecStartPre=+/usr/bin/systemctl --no-block start tvbench-splash.service$' "$launcher" || bad "a launcher restart does not bring the splash back"
grep -q '^Before=sysinit.target$' "$splash" && grep -q '^Conflicts=.*splash' "$launcher" && bad "the launcher stops the splash"
grep -q 'tvbench-splash.service' "$repo/buildroot/board/tvbench/post-build.sh" || bad "post-build does not enable the splash"
if command -v cargo > /dev/null 2>&1; then
    (cd "$repo" && cargo check --quiet -p tv-app --no-default-features --features os --bin tvbench-splash) || bad "the os-only splash does not build without the desktop stack"
    tree=$(cd "$repo" && cargo tree -p tv-app --no-default-features --features os -e normal --prefix none 2> /dev/null) || bad "cargo tree failed for the os-only splash"
    echo "$tree" | grep -qiE '(^|/)(ffmpeg|libav)' && bad "the os-only splash pulls in ffmpeg"
else
    bad "cargo is missing: the os-only splash build was not checked"
fi
grep -q 'tvbench-splash.service' "$repo/scripts/test-debian-scripts.sh" || bad "the deb test does not check the splash"
for h in tvbench-display-check tvbench-launcher-crash; do
    grep -q 'tvbench-splash' "$overlay/usr/libexec/$h" || bad "$h prints on the tty without releasing the splash"
done
grep -qE '^RuntimeWatchdogSec=' "$pi5/overlay/etc/systemd/system.conf.d/watchdog.conf" || bad "no RuntimeWatchdogSec"
wd=$(sed -n 's/^RuntimeWatchdogSec=//p' "$pi5/overlay/etc/systemd/system.conf.d/watchdog.conf")
[ "${wd:-99}" -le 15 ] || bad "RuntimeWatchdogSec=$wd exceeds the 15 s bcm2835 limit and resets the board"
grep -rqE '^(DefaultStartLimitAction|CrashAction)=' "$pi5/overlay/etc/systemd/system.conf.d" "$overlay/etc/systemd" 2>/dev/null &&
    bad "system.conf sets an action that reboots on a crash loop"

grep -q '^ExecStart=/usr/bin/tvbench-net$' "$overlay/usr/lib/systemd/system/tvbench-net.service" || bad "tvbench-net unit has no fixed ExecStart"
[ -L "$overlay/etc/systemd/system/multi-user.target.wants/tvbench-net.service" ] || bad "tvbench-net is not enabled"
grep -q '^User=' "$overlay/usr/lib/systemd/system/tvbench-net.service" && bad "tvbench-net must run as root"
[ -x "$overlay/usr/libexec/tvbench-display-check" ] || bad "tvbench-display-check is not executable"
[ -L "$overlay/etc/systemd/system/multi-user.target.wants/tvbench-display-check.service" ] || bad "tvbench-display-check is not enabled"

pw=$overlay/usr/lib/systemd/system
grep -q '^PathChanged=/run/tvbench/power-request$' "$pw/tvbench-power.path" || bad "power path does not watch the request file"
grep -q '^Unit=tvbench-power.service$' "$pw/tvbench-power.path" || bad "power path starts the wrong unit"
grep -q '^ExecStart=/usr/bin/tvbench-power$' "$pw/tvbench-power.service" || bad "power unit has no fixed ExecStart"
grep -q '^Type=oneshot$' "$pw/tvbench-power.service" || bad "power unit is not oneshot"
grep -qE '^(User|Group)=' "$pw/tvbench-power.service" && bad "power unit must run as root"
grep -qE '^(ExecStart|Environment|EnvironmentFile)=.*(sh|bash|sudo)' "$pw/tvbench-power.service" && bad "power unit runs a shell"
[ -L "$overlay/etc/systemd/system/multi-user.target.wants/tvbench-power.path" ] || bad "tvbench-power.path is not enabled"
if [ -n "${TVBENCH_POWER_BIN:-}" ]; then
    pr=$work/power; mkdir -p "$pr/bin" "$pr/run"
    for t in systemctl cec-ctl; do
        printf '#!/bin/sh\necho "%s $*" >> "%s/ran"\n' "$t" "$pr" > "$pr/bin/$t"
        chmod +x "$pr/bin/$t"
    done
    printf 'root:x:0:0:r:/root:/bin/sh\ntvbench:x:%s:%s:t:/:/bin/false\n' "$(id -u)" "$(id -g)" > "$pr/passwd"
    while read -r word want; do
        : > "$pr/ran"; printf '%s\n' "$word" > "$pr/run/power-request"
        PATH=$pr/bin TVBENCH_POWER_DIR=$pr/run TVBENCH_POWER_PASSWD=$pr/passwd "$TVBENCH_POWER_BIN" 2> /dev/null
        [ "$(cat "$pr/ran")" = "$want" ] || bad "power word $word ran '$(cat "$pr/ran")' not '$want'"
        [ ! -e "$pr/run/power-request" ] || bad "power word $word left the request file"
    done <<'E'
poweroff systemctl poweroff
reboot systemctl reboot
restart-launcher systemctl restart tvbench.service
tv-standby cec-ctl --to 0 --standby
tv-on cec-ctl --to 0 --image-view-on
E
    for text in 'poweroff now' 'reboot;poweroff' '' 'halt'; do
        : > "$pr/ran"; printf '%s\n' "$text" > "$pr/run/power-request"
        PATH=$pr/bin TVBENCH_POWER_DIR=$pr/run TVBENCH_POWER_PASSWD=$pr/passwd "$TVBENCH_POWER_BIN" 2> /dev/null
        [ ! -s "$pr/ran" ] || bad "hostile power request '$text' ran something"
    done
fi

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

for f in tvbench-boot-record tvbench-launcher-crash; do
    [ -x "$overlay/usr/libexec/$f" ] || bad "$f is not executable"
done
grep -q '^OnFailure=tvbench-launcher-failed.service' "$overlay/usr/lib/systemd/system/tvbench.service" || bad "launcher has no OnFailure"
grep -q '^ExecStopPost=.*tvbench-launcher-crash stop' "$overlay/usr/lib/systemd/system/tvbench.service" || bad "launcher has no crash capture"
grep -q '^Storage=persistent' "$overlay/usr/lib/systemd/journald.conf.d/tvbench.conf" || bad "journal is not persistent"

d=$work/diag
fake=$work/fake
mkdir -p "$fake" "$work/bootdir"
cat > "$fake/journalctl" <<'E'
#!/bin/bash
case "$*" in
    *-u\ tvbench.service*-o\ cat*) echo 'tvbench.service: Main process exited, code=killed, status=11/SEGV'; echo 'tvbench.service: Scheduled restart job, restart counter is at 5.' ;;
    *-k*) echo 'hwmon hwmon3: Undervoltage detected!' ;;
    *-n\ 100*) echo '[1.0] last line of previous boot' ;;
    *-n\ 50*) echo '[2.0] launcher line' ;;
    *-n\ 1\ *) echo '[   38.512345] tvbench last line' ;;
esac
E
cat > "$fake/systemctl" <<'E'
#!/bin/bash
echo 4
E
chmod +x "$fake/journalctl" "$fake/systemctl"
record() {
    TVBENCH_DIAG_DIR=$d TVBENCH_BOOT_DIR=$work/bootdir TVBENCH_NO_REMOUNT=1 TVBENCH_JOURNALCTL=$fake/journalctl \
        TVBENCH_SYSTEMCTL=$fake/systemctl TVBENCH_UPTIME_FILE=$work/uptime TVBENCH_PSTORE_DIR=$work/pstore \
        TVBENCH_HWMON_DIR=$work/hwmon TVBENCH_RAUC=true TVBENCH_FDTGET=false TVBENCH_DIAG_OWNER=$(id -un) \
        TVBENCH_DISPLAY_CHECK_TTY=$work/tty TVBENCH_CRASH_WINDOW=60 TVBENCH_DATA_DIR=$work TVBENCH_FIRST_FRAME=$work/frame \
        TVBENCH_FRAME_WAIT=1 TVBENCH_NO_REMOUNT=1 TVBENCH_BOOT_DIAG=$overlay/usr/libexec/tvbench-boot-diag "$@"
}
mkdir -p "$work/pstore"; echo oops > "$work/pstore/dmesg-ramoops-0"
record "$overlay/usr/libexec/tvbench-boot-record" start
[ "$(sed -n 's/^previous_boot_shutdown=//p' "$d/boot-1.txt")" = none ] || bad "first boot not marked none"
record "$overlay/usr/libexec/tvbench-boot-record" start
grep -q '^previous_boot_shutdown=unclean' "$d/boot-2.txt" || bad "boot 2 after no shutdown is not unclean"
grep -q '^previous_boot_launcher_restarts=5' "$d/boot-2.txt" || bad "restarts not in the boot record"
grep -q 'status=11/SEGV' "$d/boot-2.txt" || bad "signal not in the boot record"
grep -q 'undervoltage_events=1' "$d/boot-2.txt" || bad "undervoltage events not in the boot record"
grep -q 'last line of previous boot' "$d/boot-2.txt" || bad "previous journal tail missing"
grep -q 'last line of previous boot' "$work/bootdir/tvbench-diag/last-boot.txt" || bad "boot record not mirrored to /boot"
[ -e "$d/pstore-0/dmesg-ramoops-0" ] || bad "pstore file not saved"
[ ! -e "$work/pstore/dmesg-ramoops-0" ] || bad "pstore not cleared"
record "$overlay/usr/libexec/tvbench-boot-record" stop
record "$overlay/usr/libexec/tvbench-boot-record" start
grep -q '^previous_boot_shutdown=clean' "$d/boot-3.txt" || bad "boot 3 after clean stop is not clean"
grep -q '^boot_count=3' "$d/state.env" || bad "state.env boot_count"
grep -q '^boot=1 time=[0-9]* uptime=38 undervoltage=1 shutdown=unclean$' "$d/boots.txt" || bad "boots.txt: unclean boot 1"
grep -q '^boot=2 time=[0-9]* uptime=38 undervoltage=1 shutdown=clean$' "$d/boots.txt" || bad "boots.txt: clean boot 2"
grep -q '^boot=3 time=[0-9]* uptime=unknown undervoltage=unknown shutdown=unknown$' "$d/boots.txt" || bad "boots.txt: running boot 3"
seq 60 | sed 's/.*/boot=& time=0 uptime=1 undervoltage=0 shutdown=clean/' > "$d/boots.txt"
record "$overlay/usr/libexec/tvbench-boot-record" start
[ "$(wc -l < "$d/boots.txt")" = 50 ] || bad "boots.txt not capped at 50"
tail -10 "$d/boots.txt" | cmp -s - "$work/bootdir/tvbench-diag/boots.txt" || bad "last 10 boots not mirrored to /boot"

: > "$work/tty"
for i in 1 2 3; do
    printf '%s.00 1.00\n' $((100 + i)) > "$work/uptime"
    SERVICE_RESULT=signal EXIT_CODE=killed EXIT_STATUS=SEGV record "$overlay/usr/libexec/tvbench-launcher-crash" stop
done
grep -c 'exit_status=SEGV' "$d/launcher-crashes.txt" | grep -qx 3 || bad "three crashes not recorded"
grep -q 'launcher line' "$d/launcher-crashes.txt" || bad "launcher journal not in crash record"
grep -q 'The launcher stopped 3 times: see /boot/tvbench-diag' "$work/tty" || bad "crash loop line not shown on screen"
grep -q 'exit_status=SEGV' "$work/bootdir/tvbench-diag/last-launcher-crash.txt" || bad "last crash not mirrored to /boot"
: > "$work/tty"
SERVICE_RESULT=success EXIT_STATUS=0 record "$overlay/usr/libexec/tvbench-launcher-crash" stop
[ ! -s "$work/tty" ] || bad "clean stop printed on screen"
grep -c 'exit_status' "$d/launcher-crashes.txt" | grep -qx 3 || bad "clean stop was recorded as a crash"
: > "$work/tty"
record "$overlay/usr/libexec/tvbench-launcher-crash" failed
grep -q 'The launcher stopped 3 times' "$work/tty" || bad "failed unit line wrong"

if git -C "$repo" rev-parse --git-dir >/dev/null 2>&1; then
    if git -C "$repo" grep -nIE '^(<<<<<<< |=======$|>>>>>>> )' -- . ':!*.md' >"$work/markers" 2>/dev/null; then
        bad "conflict markers in the tracked tree: $(head -3 "$work/markers" | tr '\n' ' ')"
    fi
fi
while IFS= read -r f; do
    case $(head -c 64 "$f" 2>/dev/null | head -1) in
        '#!'*bash* | '#!'*/sh*) bash -n "$f" 2>/dev/null || bad "syntax error in ${f#"$repo"/}" ;;
    esac
done < <(find "$repo/buildroot/board" "$repo/scripts" -type f)

target=$work/target
mkdir -p "$target/usr/lib" "$target/etc"
TARGET_DIR=$target bash "$repo/buildroot/board/tvbench/post-build.sh" >/dev/null 2>&1 || bad "post-build.sh failed on a fake tree"
while IFS= read -r link; do
    dest=$(readlink "$link")
    [ "$dest" = /dev/null ] && continue
    [ -e "$overlay$dest" ] || [ -e "$pi5/overlay$dest" ] || bad "post-build enables $dest but no overlay has it"
done < <(find "$target/etc/systemd/system" -type l)
for u in tvbench-boot-record tvbench-boot-frame tvbench-journal-dir tvbench-hdmi-link; do
    [ -L "$target/etc/systemd/system/multi-user.target.wants/$u.service" ] || bad "$u is not enabled by post-build"
done
[ -L "$target/etc/systemd/system/sysinit.target.wants/var-log-journal.mount" ] || bad "var-log-journal.mount is not enabled"

hdmi=$work/hdmi
mkdir -p "$hdmi/dri/0" "$hdmi/boot"
cp "$repo/crates/tv-app/tests/data/drm_state_sample.txt" "$hdmi/dri/0/state"
TVBENCH_DRI_DIR=$hdmi/dri TVBENCH_BOOT_DIR=$hdmi/boot TVBENCH_DIAG_DIR=$hdmi/diag TVBENCH_RUN_DIR=$hdmi/run \
    TVBENCH_NO_MOUNT=1 TVBENCH_NO_REMOUNT=1 TVBENCH_DIAG_OWNER="$(id -un):$(id -gn)" \
    bash "$overlay/usr/libexec/tvbench-hdmi-link" once >/dev/null 2>&1
for want in 'crtc[84]: crtc-2' 'active=1' 'mode: "3840x2160"' 'crtc=crtc-2'; do
    grep -qF "$want" "$hdmi/run/hdmi-state" || bad "hdmi-state lacks $want"
done

unit=$overlay/usr/lib/systemd/system/tvbench.service
start=$overlay/usr/libexec/tvbench-start
grep -qE '^ExecStart=/usr/libexec/tvbench-start$' "$unit" || bad "tvbench.service does not start through tvbench-start"
[ -x "$start" ] || bad "tvbench-start is not executable"
grep -q '^Environment=LIBSEAT_BACKEND=seatd$' "$unit" || bad "tvbench.service lacks LIBSEAT_BACKEND=seatd"
grep -q '^EnvironmentFile=-/boot/tvbench.env$' "$unit" || bad "tvbench.service does not read /boot/tvbench.env"
grep -q '^After=seatd.service' "$unit" || bad "tvbench.service does not wait for seatd"
grep -q 'TVBENCH_DISPLAY=direct' "$unit" && bad "tvbench.service selects direct by default"
for g in video input render seat; do
    grep -E '^SupplementaryGroups=' "$unit" | grep -qw "$g" || bad "tvbench.service lacks group $g"
done
grep -q 'BR2_PACKAGE_CAGE' "$repo/buildroot/package/tvbench/Config.in" || bad "cage is no longer selected"
grep -q 'cage' "$repo/buildroot/package/tvbench/tvbench.mk" || bad "tvbench.mk lost the cage dependency"
grep -q 'direct-drm' "$repo/buildroot/package/tvbench/tvbench.mk" || bad "tvbench.mk lacks the direct-drm feature"
[ -f "$overlay/usr/lib/udev/rules.d/71-tvbench-seat.rules" ] || bad "seat udev rules missing"

s=$work/start
mkdir -p "$s"
run_start() {
    env -i PATH="$PATH" TVBENCH_DIAG_DIR="$s" TVBENCH_FIRST_FRAME="$s/first-frame" \
        TVBENCH_CAGE_CMD="echo cage-ran" TVBENCH_DIRECT_CMD="$s/direct-bin" \
        TVBENCH_DIRECT_WATCH_SECS=2 "$@" bash "$start" 2>&1
}
printf '#!/bin/bash\necho direct-ran\nexit 1\n' > "$s/direct-bin"
chmod +x "$s/direct-bin"
out=$(run_start)
echo "$out" | grep -q 'direct-ran' || bad "unset TVBENCH_DISPLAY did not run direct"
echo "$out" | grep -q 'display direct' || bad "unset TVBENCH_DISPLAY did not say display direct"
rm -f "$s/direct-failures"
out=$(run_start TVBENCH_DISPLAY=cage)
echo "$out" | grep -q 'cage-ran' || bad "TVBENCH_DISPLAY=cage did not run cage"
echo "$out" | grep -q 'direct-ran' && bad "TVBENCH_DISPLAY=cage ran direct"
[ -e "$s/direct-failures" ] && bad "cage start touched the failure counter"
rm -f "$s/direct-failures"
out=$(env -i PATH="$PATH" TVBENCH_DIAG_DIR="$s" TVBENCH_FIRST_FRAME="$s/first-frame" TVBENCH_CAGE_CMD=/nonexistent/cage TVBENCH_DIRECT_CMD="$s/direct-bin" TVBENCH_DIRECT_WATCH_SECS=2 bash "$start" 2>&1)
echo "$out" | grep -q 'direct-ran' || bad "a box without cage did not run direct"
echo "$out" | grep -q 'using cage' && bad "a box without cage tried to use cage after a failed direct start"
rm -f "$s/direct-failures"
out=$(run_start TVBENCH_DISPLAY=direct)
echo "$out" | grep -q 'direct-ran' || bad "TVBENCH_DISPLAY=direct did not run direct"
[ "$(cat "$s/direct-failures")" = 1 ] || bad "first direct start did not count"
out=$(run_start TVBENCH_DISPLAY=direct)
echo "$out" | grep -q 'direct-ran' || bad "second direct start did not run direct"
out=$(run_start TVBENCH_DISPLAY=direct)
echo "$out" | grep -q 'cage-ran' || bad "third start did not fall back to cage"
echo "$out" | grep -q 'direct-ran' && bad "third start still ran direct"
echo "$out" | grep -q 'using cage' || bad "fallback did not say why"
printf '#!/bin/bash\necho direct-ran\ntouch "$TVBENCH_FIRST_FRAME"\nsleep 3\n' > "$s/direct-bin"
echo 1 > "$s/direct-failures"
run_start TVBENCH_DISPLAY=direct > /dev/null
[ "$(cat "$s/direct-failures")" = 0 ] || bad "a first frame did not clear the failure counter"

printf '#!/bin/bash\necho "direct display failed at scanout: no flip event within 200 ms" >&2\nexit 1\n' > "$s/direct-bin"
echo 0 > "$s/direct-failures"
rm -f "$s/first-frame"
out=$(run_start TVBENCH_DISPLAY=direct)
echo "$out" | grep -q 'failed at scanout' || bad "the scanout stage was not in the log"
echo "$out" | grep -q 'cage-ran' || bad "a scanout failure did not run cage in the same start"
[ "$(cat "$s/direct-failures")" = 1 ] || bad "the scanout failure was not counted"
printf '#!/bin/bash\ntouch "$TVBENCH_FIRST_FRAME"\nexit 1\n' > "$s/direct-bin"
out=$(run_start TVBENCH_DISPLAY=direct)
echo "$out" | grep -q 'cage-ran' && bad "a crash after the first frame ran cage in the same start"
rm -f "$s/first-frame"

printf '#!/bin/bash\ntouch "$TVBENCH_FIRST_FRAME"\nsleep 1\nexit 1\n' > "$s/direct-bin"
echo 0 > "$s/direct-failures"
for i in 1 2 3 4; do
    out=$(run_start TVBENCH_DISPLAY=direct TVBENCH_DIRECT_WATCH_SECS=4)
    echo "$out" | grep -q 'cage-ran' && bad "transient crash $i after a frame sent the box to cage"
    sleep 2
    [ "$(cat "$s/direct-failures")" = 0 ] || bad "transient crash $i after a frame left the counter at $(cat "$s/direct-failures")"
done

printf '#!/bin/bash\nexit 1\n' > "$s/direct-bin"
touch "$s/first-frame"
echo 0 > "$s/direct-failures"
out=$(run_start TVBENCH_DISPLAY=direct)
echo "$out" | grep -q 'cage-ran' || bad "a stale first frame marker hid a failed start"
[ "$(cat "$s/direct-failures")" = 1 ] || bad "a stale first frame marker cleared the counter"
rm -f "$s/first-frame"

sys=$overlay/usr/lib/systemd/system
for u in tvbench-ssh.path tvbench-ssh.service tvbench-ssh-switch.service; do
    [ -f "$sys/$u" ] || { bad "$u is missing"; continue; }
    [ -L "$overlay/etc/systemd/system/multi-user.target.wants/$u" ] || bad "$u is not enabled"
    grep -nvE '^($|#|\[(Unit|Service|Path|Install)\]$|[A-Za-z]+=.*$)' "$sys/$u" && bad "$u has a line systemd cannot read"
done
grep -q '^PathChanged=/data/tvbench/ssh/enabled$' "$sys/tvbench-ssh.path" || bad "ssh path does not watch the flag"
grep -q '^Unit=tvbench-ssh-switch.service$' "$sys/tvbench-ssh.path" || bad "ssh path starts the wrong unit"
grep -q '^ExecStart=/usr/libexec/tvbench-ssh-switch apply$' "$sys/tvbench-ssh-switch.service" || bad "ssh switch unit has no fixed ExecStart"
grep -q '^ExecCondition=/usr/libexec/tvbench-ssh-switch allowed$' "$sys/tvbench-ssh.service" || bad "ssh service ignores the flag"
for want in TVBENCH_SSH_DIR=/data/tvbench/ssh TVBENCH_BOOT_ENV=/boot/tvbench.env; do
    grep -q "^Environment=$want\$" "$sys/tvbench.service" || bad "tvbench.service lacks $want"
done

ssh=$work/ssh-switch
mkdir -p "$ssh/bin" "$ssh/root"
ssh=$(cd -P "$ssh" && pwd -P)
printf '#!/bin/sh\necho "$*" >> "%s"\n' "$ssh/calls" > "$ssh/bin/systemctl"
printf '#!/bin/sh\necho "ssh-ed25519 AAAAfake root@box"\n' > "$ssh/bin/dropbearkey"
chmod +x "$ssh/bin/systemctl" "$ssh/bin/dropbearkey"
printf 'ssh-ed25519 AAAA one\n\n# note\nssh-ed25519 BBBB two\n' > "$ssh/root/keys"
switch() {
    PATH=$ssh/bin:$PATH TVBENCH_SSH_DIR=$ssh/data TVBENCH_BOOT_ENV=$ssh/boot.env \
        TVBENCH_SSH_AUTHORIZED=$ssh/root/keys "$overlay/usr/libexec/tvbench-ssh-switch" "$@" >/dev/null 2>&1
}
last() { tail -n 1 "$ssh/calls" 2>/dev/null; }
switch apply || bad "ssh switch failed on a fresh box"
[ "$(last)" = "start tvbench-ssh.service" ] || bad "ssh is not started by default: $(last)"
[ -f "$ssh/data/enabled" ] || bad "root does not make the flag file for the launcher"
[ "$(cat "$ssh/data/authorized_keys.count")" = 2 ] || bad "key count is wrong"
echo off > "$ssh/data/enabled"
switch apply
[ "$(last)" = "stop tvbench-ssh.service" ] || bad "off does not stop ssh: $(last)"
switch allowed && bad "the service may start while the flag is off"
echo on > "$ssh/data/enabled"
switch allowed || bad "the service may not start while the flag is on"
: > "$ssh/data/dropbear_ed25519_host_key"
switch apply
[ "$(cat "$ssh/data/dropbear_ed25519_host_key.pub")" = "ssh-ed25519 AAAAfake root@box" ] || bad "the public host key is not published"
echo TVBENCH_SSH=off > "$ssh/boot.env"
switch apply
[ "$(last)" = "stop tvbench-ssh.service" ] || bad "boot env does not win: $(last)"
echo untouched > "$ssh/victim"
ln -sf "$ssh/victim" "$ssh/data/authorized_keys.count"
switch apply
[ "$(cat "$ssh/victim")" = untouched ] || bad "root followed a symlink in the ssh directory"
rm -rf "$ssh/data"
ln -s "$ssh/root" "$ssh/data"
switch allowed && bad "a symlinked ssh directory is accepted"

for check in modules cec ssh; do
    if "$repo/scripts/check-$check.sh" "$work/no-build-output" >/dev/null 2>&1; then
        bad "check-$check.sh passes when the build output is missing"
    fi
done

[ "$fail" = 0 ] && echo "test-boot-units: ok"
exit "$fail"
