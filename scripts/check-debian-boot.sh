#!/bin/bash
set -uo pipefail

img=${1:?usage: check-debian-boot.sh image.img [out-dir]}
here=$(cd "$(dirname "$0")" && pwd)
key=${TVBENCH_SSH_KEY:-$HOME/.ssh/agents}
pub=${TVBENCH_SSH_KEYS:-$key.pub}
port=${SSH_PORT:-22600}
out=${TVBENCH_BOOT_OUT:-/var/tmp/tvbench-boot}
frame_secs=${TVBENCH_FRAME_SECS:-300}
pi_only_units=${TVBENCH_PI_ONLY_UNITS:-rpi-eeprom-update.service}
fail=0

[ -r "$key" ] && [ -r "$pub" ] || { echo "need the private key $key and the public key $pub" >&2; exit 2; }

check() {
    local name=$1
    shift
    if "$@" > /dev/null 2>&1; then echo "ok   $name"; else echo "FAIL $name"; fail=1; fi
}

box() {
    ssh -i "$key" -p "$port" -o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=10 root@127.0.0.1 "$@"
}

if ! "$here/qemu-boot-debian.sh" "$img" "$out"; then
    echo "FAIL boot: no ssh banner, serial log $out/serial.log"
    tail -40 "$out/serial.log" 2> /dev/null
    kill "$(cat "$out/qemu.pid")" 2> /dev/null
    exit 1
fi
stop() { kill "$(cat "$out/qemu.pid")" 2> /dev/null; }
[ -n "${TVBENCH_BOOT_KEEP:-}" ] || trap stop EXIT

check "ssh accepts the key" box true
want=$(ssh-keygen -lf "$pub" | awk '{print $2}')
got=$(box cat /root/.ssh/authorized_keys | ssh-keygen -lf /dev/stdin | awk '{print $2}')
check "authorized key fingerprint equals $want" test -n "$want" -a "$want" = "$got"
echo "ssh as root: $(box 'id -un; hostname')" | tr '\n' ' '
echo

host_keys_present() { [ "$(box 'ls /etc/ssh/ssh_host_*_key | wc -l')" -ge 1 ]; }
modules_mount_active() {
    box 'systemctl is-active "usr-lib-modules-*.mount"' | grep -qx active
}
check "kernel modules disk mounted (usr-lib-modules mount active)" modules_mount_active
dri_card_present() {
    local waited=0
    while [ "$waited" -lt 60 ]; do
        box 'ls /dev/dri/card*' > /dev/null 2>&1 && return 0
        sleep 2
        waited=$((waited + 2))
    done
    return 1
}
check "a DRM card exists in /dev/dri within 60 s" dri_card_present
check "ssh host keys exist" host_keys_present
check "ssh.service active" test "$(box systemctl is-active ssh)" = active
first_boot_ran() { box 'systemctl show -p Result -p ActiveState tvbench-first-boot' | grep -q 'Result=success'; }
check "tvbench-first-boot.service ran" first_boot_ran
echo "first boot: $(box 'systemctl is-active tvbench-first-boot' | tr '\n' ' ')"

failed=$(box 'systemctl --failed --no-legend --plain | awk "{print \$1}"')
unexpected=
for u in $failed; do
    case " $pi_only_units " in
        *" $u "*) echo "note $u fails in qemu: needs the Pi (eeprom and firmware)" ;;
        *) unexpected="$unexpected $u" ;;
    esac
done
check "systemctl --failed lists only Pi units${unexpected:+ (unexpected:$unexpected)}" test -z "$unexpected"

tvbench_state() {
    local waited=0
    while [ "$waited" -lt "$frame_secs" ]; do
        [ "$(box systemctl is-active tvbench)" = active ] && return 0
        sleep 5
        waited=$((waited + 5))
    done
    return 1
}
check "tvbench.service active" tvbench_state
echo "tvbench: $(box 'systemctl show tvbench -p ActiveState -p SubState -p ExecMainStatus -p NRestarts' | tr '\n' ' ')"
echo "tvbench processes: $(box 'ps -o user=,comm= -C tvbench | tr -s " " | tr "\n" ";"')"
runs_as_tvbench() { [ "$(box 'ps -o user= -C tvbench | sort -u | tr -d "\n "')" = tvbench ]; }
check "tvbench runs as user tvbench" runs_as_tvbench
frame_marker() {
    local waited=0
    while [ "$waited" -lt "$frame_secs" ]; do
        box test -e /run/tvbench/first-frame && return 0
        sleep 5
        waited=$((waited + 5))
    done
    return 1
}
if frame_marker; then
    echo "ok   first frame marker /run/tvbench/first-frame"
else
    echo "note no first frame marker in $frame_secs s, journal:"
    box 'journalctl -b -u tvbench --no-pager -o cat | tail -15'
fi

journal_persists() { box 'test -d /var/log/journal && journalctl --header 2> /dev/null | grep -q . ; test -d /var/log/journal'; }
check "journald persistent (/var/log/journal)" journal_persists

echo "--- listening"
box 'ss -ltn | tail -n +2'
exit "$fail"
