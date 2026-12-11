#!/bin/bash
set -uo pipefail
PATH=$PATH:/sbin:/usr/sbin

img=${1:?usage: image-table.sh image.img [partition 1|2]}
part=${2:-2}

start=$(sfdisk -J "$img" | jq -r ".partitiontable.partitions[$((part - 1))].start")
dev="$img?offset=$((start * 512))"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

dirs=("")
: > "$work/all"
while [ "${#dirs[@]}" -gt 0 ]; do
    : > "$work/cmd"
    for d in "${dirs[@]}"; do
        echo "ls -p /$d" >> "$work/cmd"
    done
    debugfs -f "$work/cmd" "$dev" 2> /dev/null | awk -v OFS='\t' '
        /^debugfs: ls -p / { sub(/^debugfs: ls -p \//, ""); dir = $0; next }
        /^\// {
            n = split($0, f, "/")
            name = f[6]
            if (name == "." || name == ".." || name == "") next
            print (dir == "" ? name : dir "/" name), f[3], f[4], f[5]
        }' > "$work/level"
    cat "$work/level" >> "$work/all"
    mapfile -t dirs < <(awk -F'\t' '$2 ~ /^040/ {print $1}' "$work/level")
done
LC_ALL=C sort "$work/all"
