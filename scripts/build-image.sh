#!/bin/bash
set -euo pipefail

board=${1:-}
case "$board" in pi5|qemu) ;; *) echo "usage: $0 pi5|qemu" >&2; exit 2 ;; esac

repo=$(cd "$(dirname "$0")/.." && pwd)
work=${TVBENCH_BUILD_DIR:-/mnt/data/cargo-target/tvbench-buildroot}
dl=${BR2_DL_DIR:-/mnt/data/tvbench-dl}
version=2026.11
sha256=55ca95e9c864403ebd87e346110a68d8c079644e9922cd886872674e4797d616
src=$work/buildroot-$version
out=$work/output-$board
jobs=${BR2_JLEVEL:-8}
memmax=${TVBENCH_MEMORY_MAX:-16G}
budget=$((400 * 1024 * 1024))

if [ -n "${TVBENCH_SSH_KEYS:-}" ] && [ ! -s "$TVBENCH_SSH_KEYS" ]; then
    echo "TVBENCH_SSH_KEYS $TVBENCH_SSH_KEYS is missing or empty" >&2
    exit 2
fi
if [ -n "${TVBENCH_SSH_KEYS:-}" ]; then
    TVBENCH_SSH_KEYS=$(realpath "$TVBENCH_SSH_KEYS")
fi

mkdir -p "$work" "$dl" "$repo/out"

if [ ! -d "$src" ]; then
    tarball=$work/buildroot-$version.tar.xz
    [ -f "$tarball" ] || curl -fsSL "https://buildroot.org/downloads/buildroot-$version.tar.xz" -o "$tarball"
    echo "$sha256  $tarball" | sha256sum -c -
    tar -C "$work" -xf "$tarball"
fi

run_make() {
    nice -n 19 systemd-run --user --wait --collect --pipe -p MemoryMax="$memmax" \
        --working-directory="$src" \
        --setenv=TVBENCH_RELEASE="${TVBENCH_RELEASE:-0}" \
        --setenv=TVBENCH_RAUC_KEYRING="${TVBENCH_RAUC_KEYRING:-}" \
        --setenv=TVBENCH_SSH_KEYS="${TVBENCH_SSH_KEYS:-}" \
        make O="$out" BR2_EXTERNAL="$repo/buildroot" BR2_DL_DIR="$dl" BR2_JLEVEL="$jobs" \
        "$@"
}

run_make "tvbench_${board}_defconfig"
for mk in "$repo"/buildroot/package/*/*.mk; do
    if grep -q '_SITE_METHOD = local$' "$mk"; then
        run_make "$(basename "$mk" .mk)-dirclean"
    fi
done
run_make

if [ "$board" = pi5 ]; then
    "$repo/scripts/check-modules.sh" "$out/target"
fi

img=$out/images/tvbench-$board.img
cp --sparse=always "$img" "$repo/out/tvbench-$board.img"
size=$(stat -c %s "$repo/out/tvbench-$board.img")
echo "image: out/tvbench-$board.img $size bytes"
echo "rootfs: $(stat -c %s "$out/images/rootfs.squashfs") bytes"
echo "budget: $budget bytes"
if [ "$size" -gt "$budget" ]; then
    echo "over the 400 MB budget by $((size - budget)) bytes"
fi
