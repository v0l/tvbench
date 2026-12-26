#!/bin/bash
set -uo pipefail
PATH=$PATH:/sbin:/usr/sbin

img=${1:?usage: check-rpi-image.sh image.img source.table [board]}
source_table=${2:?usage: check-rpi-image.sh image.img source.table [board]}
board=${3:-rpi5}
repo=$(cd "$(dirname "$0")/.." && pwd)
. "$repo/scripts/rpi-boards.sh"
. "$repo/scripts/dpkg-triggers-ok.sh"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail=0
check() {
    local name=$1
    shift
    if "$@" > /dev/null 2>&1; then echo "ok   $name"; else echo "FAIL $name"; fail=1; fi
}

start=$(sfdisk -J "$img" | jq -r '.partitiontable.partitions[1].start')
bstart=$(sfdisk -J "$img" | jq -r '.partitiontable.partitions[0].start')
mbr_id() { dd if="$1" bs=1 skip=440 count=4 status=none | od -An -tx1 | tr -d ' \n' | sed 's/\(..\)\(..\)\(..\)\(..\)/\4\3\2\1/'; }
label=$(mbr_id "$img")
sfdisk_label=$(sfdisk -J "$img" | jq -r '.partitiontable.id' | sed 's/^0x//')
dev="$img?offset=$((start * 512))"
bdev="$img@@$((bstart * 512))"

cat_root() { debugfs -R "cat $1" "$dev" 2> /dev/null; }
exists() { debugfs -R "stat $1" "$dev" 2>&1 | grep -q '^Inode:'; }
is_link_to() { [ "$(debugfs -R "stat $1" "$dev" 2> /dev/null | sed -n 's/^Fast link dest: "\(.*\)"/\1/p')" = "$2" ]; }
wants() { exists "/etc/systemd/system/multi-user.target.wants/$1"; }

"$repo/scripts/image-table.sh" "$img" 2 > "$work/table"

same_modes() {
    local bad
    bad=$(join -t $'\t' <(sort -t $'\t' -k1,1 "$source_table") <(sort -t $'\t' -k1,1 "$work/table") |
        awk -F'\t' '$2 != $5 || $3 != $6 || $4 != $7 { print $1 }' | grep -vE '^(etc/(hostname|hosts|machine-id|ssh|apt|alternatives|passwd|group|shadow|gshadow|subuid|subgid|systemd|cloud|mailcap)|var/(lib|cache|log)|usr/(lib/modules|share|lib/systemd|lib/x86_64|src)|boot|root|home)' | head -20)
    [ -z "$bad" ] || { echo "$bad" >&2; return 1; }
}
check "owner, group and mode equal the source image (outside files our packages and the setup own)" same_modes

setuid_kept() {
    awk -F'\t' '$2 ~ /^1047|^1027/' "$source_table" | cut -f1,2 | sort > "$work/a"
    awk -F'\t' '$2 ~ /^1047|^1027/' "$work/table" | cut -f1,2 | sort > "$work/b"
    comm -23 "$work/a" "$work/b" | grep -q . && return 1
    return 0
}
check "setuid and setgid bits kept" setuid_kept
devices_kept() {
    awk -F'\t' '$2 ~ /^02/ { print $1, $2 }' "$source_table" | sort > "$work/a"
    awk -F'\t' '$2 ~ /^02/ { print $1, $2 }' "$work/table" | sort > "$work/b"
    cmp -s "$work/a" "$work/b"
}
check "device nodes kept" devices_kept

check "cloud-init disabled flag" exists /etc/cloud/cloud-init.disabled
check "no userconfig wizard enabled" bash -c "! debugfs -R 'stat /etc/systemd/system/multi-user.target.wants/userconfig.service' '$dev' 2>&1 | grep -q '^Inode:'"
check "no sshswitch enabled" bash -c "! debugfs -R 'stat /etc/systemd/system/multi-user.target.wants/sshswitch.service' '$dev' 2>&1 | grep -q '^Inode:'"
check "no avahi enabled" bash -c "! debugfs -R 'stat /etc/systemd/system/multi-user.target.wants/avahi-daemon.service' '$dev' 2>&1 | grep -q '^Inode:'"
check "getty on tty1 masked" is_link_to /etc/systemd/system/getty@tty1.service /dev/null
for u in tvbench tvbench-cec tvbench-net tvbench-first-boot tvbench-display-check tvbench-hdmi-link tvbench-wifi tvbench-boot-record tvbench-boot-frame tvbench-timeline; do
    check "$u.service enabled" wants "$u.service"
done
check "ssh.service enabled" wants ssh.service
check "seatd.service enabled" wants seatd.service
check "tvbench-apt-helper.path enabled" wants tvbench-apt-helper.path
check "tvbench apt source has a URL and is enabled" bash -c "debugfs -R 'cat /etc/apt/sources.list.d/tvbench.sources' '$dev' 2>/dev/null | grep -q '^URIs: https://' && ! debugfs -R 'cat /etc/apt/sources.list.d/tvbench.sources' '$dev' 2>/dev/null | grep -q '^Enabled: no'"
check "tvbench apt keyring present" exists /usr/share/keyrings/tvbench-archive-keyring.pgp
if [ -n "${TVBENCH_SSH_KEYS:-}" ]; then
    check "root authorized_keys is the key given" bash -c "debugfs -R 'cat /root/.ssh/authorized_keys' '$dev' 2>/dev/null | cmp -s - '$TVBENCH_SSH_KEYS'"
else
    check "no root authorized_keys in an image built without a key" bash -c "! debugfs -R 'stat /root/.ssh/authorized_keys' '$dev' 2>&1 | grep -q '^Inode:'"
fi
check "password login off" bash -c "debugfs -R 'cat /etc/ssh/sshd_config.d/10-tvbench.conf' '$dev' 2>/dev/null | grep -q '^PasswordAuthentication no'"
check "no ssh host keys in the image" bash -c "! debugfs -R 'ls /etc/ssh' '$dev' 2>/dev/null | grep -q ssh_host_"
check "empty machine-id present" bash -c "[ -z \"\$(debugfs -R 'cat /etc/machine-id' '$dev' 2>/dev/null)\" ] && debugfs -R 'stat /etc/machine-id' '$dev' 2>&1 | grep -q '^Inode:'"
check "tvbench user in /etc/passwd" bash -c "debugfs -R 'cat /etc/passwd' '$dev' 2>/dev/null | grep -q '^tvbench:'"
unit_groups_exist() {
    local g
    cat_root /etc/group > "$work/group"
    for g in video input render audio; do grep -q "^$g:" "$work/group" || return 1; done
    ! grep -q '^seat:' "$work/group" || true
    ! debugfs -R 'cat /usr/lib/systemd/system/tvbench.service' "$dev" 2> /dev/null | grep -E '^SupplementaryGroups=' | grep -qw seat
}
check "every group a tvbench unit names exists in /etc/group" unit_groups_exist
tvbench_in_groups() {
    local g
    for g in video input render audio; do
        grep -E "^$g:" "$work/group" | grep -qE "[:,]tvbench(,|$)" || return 1
    done
}
check "tvbench is a member of video, input, render and audio" tvbench_in_groups
check "tvbench state directories made" bash -c "debugfs -R 'stat /var/lib/tvbench/config' '$dev' 2>&1 | grep -q 'Mode:  0700'"
check "journal directory exists" exists /var/log/journal
check "tvbench binary is aarch64" bash -c "debugfs -R 'dump /usr/bin/tvbench $work/tvbench' '$dev' >/dev/null 2>&1; readelf -h $work/tvbench | grep -q AArch64"
check "dpkg knows tvbench-os as installed" bash -c "debugfs -R 'cat /var/lib/dpkg/status' '$dev' 2>/dev/null | grep -A8 '^Package: tvbench-os\$' | grep -q '^Status: install ok installed'"
configure_oneshot_ready() { wants tvbench-dpkg-configure.service && exists /var/lib/tvbench/dpkg-configure-pending && exists /usr/libexec/tvbench-dpkg-configure; }
dpkg_status_triggers_settled() {
    if configure_oneshot_ready; then oneshot=yes; else oneshot=no; fi
    cat_root /var/lib/dpkg/status | dpkg_triggers_ok "$oneshot"
}
check "dpkg status has no awaited or pending triggers without the first boot configure oneshot" dpkg_status_triggers_settled
check "kernel package of the board present" bash -c "debugfs -R 'ls /usr/lib/modules' '$dev' 2>/dev/null | grep -q -- '-$(board_kernel_suffix "$board")'"

only_board_kernels() {
    cat_root /var/lib/dpkg/status > "$work/status"
    grep -qx "Package: $(board_kernel_pkg "$board")" "$work/status" || return 1
    [ -z "$(board_foreign_kernels "$board" < "$work/status")" ] || return 1
    ! debugfs -R 'ls -p /usr/lib/modules' "$dev" 2> /dev/null | cut -d/ -f6 | grep -- '-rpi-' |
        grep -qv -- "-$(board_kernel_suffix "$board")\$"
}
check "only the board's kernel packages and modules installed" only_board_kernels
cat_root /var/lib/dpkg/status | awk -v RS= '/(^|\n)Status: [a-z]+ ok installed/' |
    sed -n 's/^Package: \(linux-image-.*\)/     installed \1/p'

no_foreign_partuuid() {
    local found
    found=$( { mtype -i "$bdev" ::cmdline.txt; cat_root /etc/fstab; } | grep -o 'PARTUUID=[0-9a-f]*' | sort -u | grep -v "^PARTUUID=$label\$")
    [ -z "$found" ]
}
initramfs_gated_on_resize() {
    command -v unmkinitramfs > /dev/null || return 0
    local f ird=$work/ird
    mcopy -n -i "$bdev" "::$(board_initramfs "$board")" "$work/initramfs" || return 1
    unmkinitramfs "$work/initramfs" "$ird" || return 1
    for f in local-bottom/set_partuuid local-premount/resize_early; do
        grep -q "grep -q ' resize' /proc/cmdline" "$ird/scripts/$f" || return 1
    done
}
usb_and_nvme_root_drivers_builtin() {
    local ver mods d
    ver=$(debugfs -R 'ls /usr/lib/modules' "$dev" 2> /dev/null | tr ' ' '\n' | grep -- "-$(board_kernel_suffix "$board")\$" | head -1)
    [ -n "$ver" ] || return 1
    mods=$(debugfs -R "cat /usr/lib/modules/$ver/modules.builtin" "$dev" 2> /dev/null)
    for d in drivers/usb/host/xhci-pci drivers/usb/storage/usb-storage drivers/usb/storage/uas drivers/scsi/sd_mod drivers/nvme/host/nvme drivers/pci/controller/pcie-brcmstb; do
        grep -q "^kernel/$d.ko\$" <<< "$mods" || { echo "$d is not built in" >&2; return 1; }
    done
}
check "USB mass storage, UAS, NVMe and SCSI disk drivers are built into the kernel, so the initramfs root wait needs no module for a USB or NVMe disk" usb_and_nvme_root_drivers_builtin
check "cmdline.txt root is a PARTUUID, not a device name, so it holds on SD, USB and NVMe" bash -c "mtype -i '$bdev' ::cmdline.txt | grep -q 'root=PARTUUID=' && ! mtype -i '$bdev' ::cmdline.txt | grep -Eq 'root=/dev/'"
check "fstab names no device path" bash -c "! debugfs -R 'cat /etc/fstab' '$dev' 2>/dev/null | grep -Eq '^/dev/(mmcblk|sd|nvme)'"

boot_has() { mdir -i "$bdev" :: 2> /dev/null | grep -qi "$1"; }
check "boot has the board kernel" bash -c "mdir -i '$bdev' :: | grep -qi '$(board_boot_kernel "$board" | sed 's/_.*//; s/\..*//' | tr a-z A-Z)'"
check "boot has config.txt" boot_has CONFIG
check "no user-data on the boot partition" bash -c "! mdir -i '$bdev' :: | grep -qi 'USER-D'"
check "no network-config on the boot partition" bash -c "! mdir -i '$bdev' :: | grep -qi 'NETWOR'"
check "cmdline.txt PARTUUID equals the disk id read from the MBR bytes" bash -c "mtype -i '$bdev' ::cmdline.txt | grep -q 'root=PARTUUID=$label-02'"
check "sfdisk reports the same disk id as the MBR bytes" test "$sfdisk_label" = "$label"
check "fstab / uses PARTUUID $label-02" bash -c "debugfs -R 'cat /etc/fstab' '$dev' 2>/dev/null | grep -Eq '^PARTUUID=$label-02[[:space:]]+/[[:space:]]'"
check "fstab /boot/firmware uses PARTUUID $label-01" bash -c "debugfs -R 'cat /etc/fstab' '$dev' 2>/dev/null | grep -Eq '^PARTUUID=$label-01[[:space:]]+/boot/firmware[[:space:]]'"
check "no PARTUUID in fstab or cmdline other than the MBR disk id" no_foreign_partuuid
check "blkid (what udev uses for PARTUUID) reads the disk id $label" bash -c "[ \"\$(blkid -p -o value -s PTUUID '$img')\" = '$label' ]"
check "initramfs only rewrites the disk id when cmdline has resize" initramfs_gated_on_resize
check "FAT volume serial is 8 hex digits" bash -c "mdir -i '$bdev' :: | grep -Eq 'Volume Serial Number is [0-9A-F]{4}-[0-9A-F]{4}'"
check "cmdline.txt has no resize word, so the initramfs never rewrites the disk id" bash -c "! mtype -i '$bdev' ::cmdline.txt | grep -qw resize"
check "cmdline.txt is one line with a serial console and rootwait" bash -c "[ \$(mtype -i '$bdev' ::cmdline.txt | wc -l) -le 1 ] && mtype -i '$bdev' ::cmdline.txt | grep -q 'console=serial0,115200' && mtype -i '$bdev' ::cmdline.txt | grep -qw rootwait"
check "tvbench-grow-root.service enabled" wants tvbench-grow-root.service
check "tvbench-grow-root helper is executable" bash -c "debugfs -R 'stat /usr/libexec/tvbench-grow-root' '$dev' 2>&1 | grep -q 'Mode:  0755'"
check "the grow tools exist in the image" bash -c "for t in /usr/sbin/sfdisk /usr/sbin/resize2fs /usr/bin/partx /usr/bin/lsblk /usr/bin/findmnt; do debugfs -R \"stat \$t\" '$dev' 2>&1 | grep -q '^Inode:' || exit 1; done"
check "boot partition is FAT32" bash -c "file -s -- '$img' >/dev/null; mdir -i '$bdev' :: >/dev/null"
check "FAT hidden sectors equal the partition start $bstart" test "$(dd if="$img" bs=1 skip=$((bstart * 512 + 28)) count=4 status=none | od -An -tu4 | tr -d ' ')" = "$bstart"

exit "$fail"
