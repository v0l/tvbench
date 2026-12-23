#!/bin/bash
set -uo pipefail
PATH=$PATH:/sbin:/usr/sbin

image=${1:?usage: verify-card.sh image.img /dev/sdX|file}
target=${2:?usage: verify-card.sh image.img /dev/sdX|file}
fail=0

die() { echo "verify-card: $*" >&2; exit 2; }

if [ ! -f "$target" ]; then
    case $target in
        /dev/disk/by-id/*) ;;
        *) echo "verify-card: $target is not a file or a /dev/disk/by-id/ path, refusing a guessed device name" >&2; exit 2 ;;
    esac
    [ -L "$target" ] && [ -b "$target" ] || { echo "verify-card: $target is not a block device link" >&2; exit 2; }
    resolved=$(readlink -f "$target")
    if [ -e "/sys/class/block/$(basename "$resolved")/partition" ]; then
        echo "verify-card: $target is a partition, give the whole disk" >&2; exit 2
    fi
    if ! dd if="$resolved" bs=1 count=1 status=none of=/dev/null 2> /dev/null; then
        echo "read the card as root: sudo scripts/verify-card.sh $image $target" >&2; exit 2
    fi
    echo "device $target -> $resolved, transport $(lsblk -dno TRAN "$resolved" 2> /dev/null | tr -d ' '), $(lsblk -dno SIZE "$resolved" 2> /dev/null | tr -d ' ')"
fi

check() {
    if [ "$2" = "$3" ]; then echo "ok   $1 ($2)"; else echo "FAIL $1: image $2, card $3"; fail=1; fi
}
mbr_id() {
    local bytes
    bytes=$(od -An -tx1 -j 440 -N 4 "$1" 2> /dev/null) || return 1
    [ -n "$bytes" ] || return 1
    printf '%s' "$bytes" | tr -d ' \n' | sed 's/\(..\)\(..\)\(..\)\(..\)/\4\3\2\1/'
}
boot_start() {
    local table start
    table=$(sfdisk -d "$1" 2> /dev/null) || return 1
    start=$(sed -n 's/^[^ ]*1 : start= *\([0-9]*\),.*/\1/p' <<< "$table" | head -1)
    [ -n "$start" ] || return 1
    printf '%s\n' "$start"
}
cmdline_uuid() {
    local start uuid
    start=$(boot_start "$1") || return 1
    uuid=$(mtype -i "$1@@$((start * 512))" ::cmdline.txt 2> /dev/null | grep -o 'root=PARTUUID=[0-9a-f]*-02' | sed 's/root=PARTUUID=//') || return 1
    [ -n "$uuid" ] || return 1
    printf '%s\n' "$uuid"
}
head_sha() { head -c "$2" "$1" 2> /dev/null | sha256sum | cut -d' ' -f1; }

size=$(stat -c %s "$image")
sync
sha=$(head_sha "$target" "$size") || die "cannot read $size bytes from $target"
img_id=$(mbr_id "$image") || die "cannot read the MBR disk id of $image"
card_id=$(mbr_id "$target") || die "cannot read the MBR disk id of $target"
img_uuid=$(cmdline_uuid "$image") || die "cannot read the root PARTUUID of $image"
card_uuid=$(cmdline_uuid "$target") || die "cannot read the root PARTUUID of $target"
check "sha256 of the first $size bytes" "$(sha256sum < "$image" | cut -d' ' -f1)" "$sha"
check "MBR disk id (bytes 440 to 443)" "$img_id" "$card_id"
check "cmdline.txt root PARTUUID" "$img_uuid" "$card_uuid"
check "cmdline.txt PARTUUID is the card's disk id plus -02" "$card_id-02" "$card_uuid"
exit "$fail"
