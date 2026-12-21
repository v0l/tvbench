#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

out=${1:-$repo/target/webos/icons}
target_dir=${CARGO_TARGET_DIR:-${TVBENCH_TARGET_ROOT:-/mnt/data/cargo-target}/tvbench-webos-icons}

export VK_ICD_FILENAMES=${VK_ICD_FILENAMES:-/usr/share/vulkan/icd.d/lvp_icd.json}
export __EGL_VENDOR_LIBRARY_FILENAMES=${__EGL_VENDOR_LIBRARY_FILENAMES:-/nonexistent}
export CARGO_TARGET_DIR=$target_dir
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}

nice -n 19 cargo run --release --locked -p tv-app --example webos_icons -- "$out"
for f in icon.png largeIcon.png splash.png; do
    [ -s "$out/$f" ] || { echo "webos-icons: $f was not written" >&2; exit 1; }
done
