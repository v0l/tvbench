#!/bin/bash
set -uo pipefail
PATH=$PATH:/sbin:/usr/sbin

image=${1:?usage: verify-card.sh image.img /dev/sdX|file}
target=${2:?usage: verify-card.sh image.img /dev/sdX|file}
fail=0

check() {
    if [ "$2" = "$3" ]; then echo "ok   $1 ($2)"; else echo "FAIL $1: image $2, card $3"; fail=1; fi
}
mbr_id() { dd if="$1" bs=1 skip=440 count=4 status=none | od -An -tx1 | tr -d ' \n' | sed 's/\(..\)\(..\)\(..\)\(..\)/\4\3\2\1/'; }
boot_start() { sfdisk -d "$1" | sed -n 's/^[^ ]*1 : start= *\([0-9]*\),.*/\1/p' | head -1; }
cmdline_uuid() {
    mtype -i "$1@@$(($(boot_start "$1") * 512))" ::cmdline.txt | grep -o 'root=PARTUUID=[0-9a-f]*-02' | sed 's/root=PARTUUID=//'
}
head_sha() { head -c "$2" "$1" | sha256sum | cut -d' ' -f1; }

size=$(stat -c %s "$image")
sync
check "sha256 of the first $size bytes" "$(sha256sum < "$image" | cut -d' ' -f1)" "$(head_sha "$target" "$size")"
check "MBR disk id (bytes 440 to 443)" "$(mbr_id "$image")" "$(mbr_id "$target")"
check "cmdline.txt root PARTUUID" "$(cmdline_uuid "$image")" "$(cmdline_uuid "$target")"
check "cmdline.txt PARTUUID is the card's disk id plus -02" "$(mbr_id "$target")-02" "$(cmdline_uuid "$target")"
exit "$fail"
