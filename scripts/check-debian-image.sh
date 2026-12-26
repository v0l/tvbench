#!/bin/bash
set -uo pipefail

if [ "${1:-}" = --boot ]; then
    shift
    exec "$(dirname "$0")/check-debian-boot.sh" "$@"
fi

. "$(dirname "$0")/dpkg-triggers-ok.sh"
. "$(dirname "$0")/rpi-boards.sh"
img=${1:-out/tvbench-rpios-pi5.img}
[ "$(id -u)" = 0 ] || { echo "run as root inside the arm64 builder" >&2; exit 2; }
[ "$(uname -m)" = aarch64 ] || { echo "run inside the arm64 builder" >&2; exit 2; }

mnt=$(mktemp -d)
loop=$(losetup --find --show --partscan "$img")
fail=0
cleanup() {
    umount "$mnt/boot/firmware" 2> /dev/null
    umount "$mnt" 2> /dev/null
    losetup -d "$loop"
    rmdir "$mnt"
}
trap cleanup EXIT

mount -o ro "${loop}p2" "$mnt"
mount -o ro "${loop}p1" "$mnt/boot/firmware"

check() {
    local name=$1
    shift
    if "$@" > /dev/null 2>&1; then echo "ok   $name"; else echo "FAIL $name"; fail=1; fi
}
absent() { [ ! -e "$1" ]; }
present() { [ -e "$1" ]; }
enabled() { [ -L "$mnt/etc/systemd/system/multi-user.target.wants/$1" ] || [ -L "$mnt/etc/systemd/system/sshd.service.wants/$1" ] || [ -e "$mnt/etc/systemd/system/multi-user.target.wants/$1" ]; }
disabled() { ! enabled "$1"; }

check "cloud-init disabled flag" present "$mnt/etc/cloud/cloud-init.disabled"
check "no user-data on the boot partition" absent "$mnt/boot/firmware/user-data"
check "no network-config on the boot partition" absent "$mnt/boot/firmware/network-config"
check "no meta-data on the boot partition" absent "$mnt/boot/firmware/meta-data"
check "no userconf.txt on the boot partition" absent "$mnt/boot/firmware/userconf.txt"
check "userconfig wizard not enabled" disabled userconfig.service
check "getty on tty1 masked" test "$(readlink "$mnt/etc/systemd/system/getty@tty1.service")" = /dev/null
check "tvbench.service enabled" enabled tvbench.service
only_board_kernels() {
    [ -z "$(board_foreign_kernels rpi5 < "$mnt/var/lib/dpkg/status")" ]
}
check "only the board's kernel packages installed" only_board_kernels
check "tvbench-cec.service enabled" enabled tvbench-cec.service
check "tvbench-net.service enabled" enabled tvbench-net.service
check "root authorized_keys written" test -s "$mnt/root/.ssh/authorized_keys"
keys_match() {
    [ -n "${TVBENCH_SSH_KEYS:-}" ] && [ -s "$TVBENCH_SSH_KEYS" ] || return 1
    local want got
    want=$(ssh-keygen -lf "$TVBENCH_SSH_KEYS" | awk '{print $2}' | sort)
    got=$(ssh-keygen -lf "$mnt/root/.ssh/authorized_keys" | awk '{print $2}' | sort)
    [ -n "$want" ] && [ "$want" = "$got" ]
}
no_test_key() { ! ssh-keygen -lf "$mnt/root/.ssh/authorized_keys" | grep -qE ' test \('; }
check "root authorized_keys fingerprints equal TVBENCH_SSH_KEYS" keys_match
check "root authorized_keys has no key commented test" no_test_key
check "password login off" grep -q '^PasswordAuthentication no' "$mnt/etc/ssh/sshd_config.d/10-tvbench.conf"
check "hostname set" test "$(cat "$mnt/etc/hostname")" = "${TVBENCH_HOSTNAME:-tvbench}"
dpkg_status_triggers_settled() {
    local oneshot=no
    [ -e "$mnt/var/lib/tvbench/dpkg-configure-pending" ] && enabled tvbench-dpkg-configure.service && oneshot=yes
    dpkg_triggers_ok "$oneshot" < "$mnt/var/lib/dpkg/status"
}
check "dpkg status has no awaited or pending triggers without the first boot configure oneshot" dpkg_status_triggers_settled
check "tvbench apt source present" present "$mnt/etc/apt/sources.list.d/tvbench.sources"
check "tvbench apt source has a URL and is enabled" bash -c "grep -q '^URIs: https://' '$mnt/etc/apt/sources.list.d/tvbench.sources' && ! grep -q '^Enabled: no' '$mnt/etc/apt/sources.list.d/tvbench.sources'"
check "tvbench apt keyring present" test -s "$mnt/usr/share/keyrings/tvbench-archive-keyring.pgp"
check "raspberry pi apt source kept" present "$mnt/etc/apt/sources.list.d/raspi.sources"
check "kernel has v3d" test -n "$(find "$mnt/lib/modules" -name 'v3d.ko*' | head -1)"
check "kernel has vc4" test -n "$(find "$mnt/lib/modules" -name 'vc4.ko*' | head -1)"
check "kernel has rpi-hevc-dec" test -n "$(find "$mnt/lib/modules" -name 'rpi-hevc-dec.ko*' | head -1)"
check "kernel has cec" test -n "$(find "$mnt/lib/modules" -name 'cec.ko*' | head -1)"
check "tvbench user exists" grep -q '^tvbench:' "$mnt/etc/passwd"
unit_groups_exist() {
    local g bad=0
    for g in $(grep -hE '^(Supplementary)?Groups?=' "$mnt"/usr/lib/systemd/system/tvbench*.service "$mnt"/etc/systemd/system/tvbench*.service 2> /dev/null | sed -E 's/^[A-Za-z]+=//' | tr ' ' '\n' | sort -u); do
        grep -q "^$g:" "$mnt/etc/group" || { echo "missing group $g" >&2; bad=1; }
    done
    return "$bad"
}
check "every group named in a unit exists in /etc/group" unit_groups_exist
check "first boot key unit present" present "$mnt/usr/lib/systemd/system/tvbench-first-boot.service"
check "first boot key unit enabled" enabled tvbench-first-boot.service
check "ssh.service enabled" enabled ssh.service
check "tvbench binary is aarch64" file -L "$mnt/usr/bin/tvbench"

echo "--- boot partition"
ls "$mnt/boot/firmware" | tr '\n' ' '
echo
echo "--- packages"
chroot "$mnt" dpkg-query -W -f='${Package} ${Version}\n' | grep -E '^(tvbench|tvbench-os|cage|seatd|libseat1|mesa-vulkan-drivers|libvulkan1|libasound2t64|v4l-utils|network-manager|openssh-server|unattended-upgrades|linux-image-rpi-2712|raspi-firmware|libavcodec61|libavformat61) '
echo "total packages: $(chroot "$mnt" dpkg-query -W | wc -l)"

exit "$fail"
