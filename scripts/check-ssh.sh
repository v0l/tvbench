#!/bin/bash
set -uo pipefail
target=${1:-${TVBENCH_BUILD_DIR:-/mnt/data/cargo-target/tvbench-buildroot}/output-pi5/target}
repo=$(cd "$(dirname "$0")/.." && pwd)
overlay=$repo/buildroot/board/tvbench/overlay
fail=0
bad() { echo "check-ssh: $*" >&2; fail=1; }

unit=usr/lib/systemd/system/tvbench-ssh.service
wants=etc/systemd/system/multi-user.target.wants/tvbench-ssh.service

sys=usr/lib/systemd/system
enabled=etc/systemd/system/multi-user.target.wants
switch_files=("$sys/tvbench-ssh.path" "$sys/tvbench-ssh-switch.service" usr/libexec/tvbench-ssh-switch)
switch_links=("$enabled/tvbench-ssh.path" "$enabled/tvbench-ssh-switch.service")
[ -f "$overlay/$unit" ] || bad "overlay lacks $unit"
[ -L "$overlay/$wants" ] || bad "overlay lacks the enable symlink $wants"
for f in "${switch_files[@]}"; do [ -f "$overlay/$f" ] || bad "overlay lacks $f"; done
for f in "${switch_links[@]}"; do [ -L "$overlay/$f" ] || bad "overlay lacks the enable symlink $f"; done
grep -q '^ExecCondition=/usr/libexec/tvbench-ssh-switch allowed$' "$overlay/$unit" 2>/dev/null ||
    bad "$unit ignores the flag"
for flag in ' -s ' ' -g ' '^Restart=always' '^Requires=data.mount' 'dropbear_ed25519_host_key'; do
    grep -q -e "$flag" "$overlay/$unit" 2>/dev/null || bad "$unit lacks $flag"
done
grep -q -e ' -B' "$overlay/$unit" 2>/dev/null && bad "$unit allows empty passwords"
grep -q 'tvbench.service' "$overlay/$unit" 2>/dev/null && bad "$unit depends on the launcher"
if git -C "$repo" ls-files | grep -q 'authorized_keys'; then bad "authorized_keys is committed"; fi

[ -d "$target" ] || { echo "check-ssh: no target dir $target" >&2; exit 1; }
[ -f "$target/$unit" ] || bad "target lacks $unit"
[ -L "$target/$wants" ] || bad "target lacks the enable symlink $wants"
for f in "${switch_files[@]}"; do [ -f "$target/$f" ] || bad "target lacks $f"; done
for f in "${switch_links[@]}"; do [ -L "$target/$f" ] || bad "target lacks the enable symlink $f"; done
[ -x "$target/usr/libexec/tvbench-ssh-switch" ] || bad "tvbench-ssh-switch is not executable"
[ -x "$target/usr/sbin/dropbear" ] || bad "target lacks /usr/sbin/dropbear"
[ -x "$target/usr/bin/dropbearkey" ] || bad "target lacks /usr/bin/dropbearkey"
[ "$(readlink "$target/etc/systemd/system/dropbear.service")" = /dev/null ] || bad "stock dropbear.service is not masked"
mode() { stat -c %a "$1" 2>/dev/null; }
if [ -n "${TVBENCH_SSH_KEYS:-}" ]; then
    ak=$target/root/.ssh/authorized_keys
    [ -s "$ak" ] || bad "target lacks a non empty root/.ssh/authorized_keys"
    [ "$(mode "$ak")" = 600 ] || bad "authorized_keys mode is $(mode "$ak"), want 600"
    [ "$(mode "$target/root/.ssh")" = 700 ] || bad "root/.ssh mode is $(mode "$target/root/.ssh"), want 700"
    [ "$(mode "$target/root")" = 700 ] || bad "root home mode is $(mode "$target/root"), want 700"
    cmp -s "$ak" "$TVBENCH_SSH_KEYS" || bad "authorized_keys differs from TVBENCH_SSH_KEYS"
else
    [ ! -e "$target/root/.ssh/authorized_keys" ] || echo "check-ssh: note: target has keys but TVBENCH_SSH_KEYS is unset"
fi

[ "$fail" -eq 0 ] && echo "check-ssh: ok"
exit "$fail"
