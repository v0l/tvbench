#!/bin/bash
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
out=${1:-out/shots}
mkdir -p "$out"
export VK_ICD_FILENAMES=${VK_ICD_FILENAMES:-/usr/share/vulkan/icd.d/lvp_icd.json}
export __EGL_VENDOR_LIBRARY_FILENAMES=${__EGL_VENDOR_LIBRARY_FILENAMES:-/usr/share/glvnd/egl_vendor.d/50_mesa.json}
cargo run --release -p tv-app --bin appshots -- "$out/app" "${SHOTS_SIZE:-1080}"
cargo run --release -p tv-app --features os --bin setupshots -- "$out/setup" "${SHOTS_SIZE:-1080}"
cargo run --release -p tv-app --bin layoutshots -- "$out/layout" "${SHOTS_LAYOUT_SIZE:-1920x1080}"
cargo run --release -p tv-app --bin readmeshots -- "$out/readme"
TVBENCH_SAVE_SHOTS=1 cargo test -p tvbench-usb --test ui
echo "shots: $out (usb maker stills in target/shots)"
