#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
target="${CARGO_TARGET_DIR:-/mnt/data/cargo-target/resume-pair}"
node="resume-pair-null"
fixture="$target/resume.mkv"
export CARGO_TARGET_DIR="$target"

"$root/scripts/make-resume-fixture.sh" "$fixture" >/dev/null

pw-loopback -n "$node" \
    --capture-props="media.class=Audio/Sink node.name=$node audio.position=[FL FR]" \
    --playback-props="node.name=$node-out node.passive=true target.object=Dummy-Driver" &
loopback=$!
cleanup() { kill "$loopback" 2>/dev/null || true; }
trap cleanup EXIT
sleep 2

run() {
    env TVBENCH_DECODE=software \
        VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
        __EGL_VENDOR_LIBRARY_FILENAMES=/nonexistent \
        PIPEWIRE_NODE="$node" PLAYCHECK_SINK=default \
        timeout 90 "$target/debug/examples/playcheck" "$fixture" 25 10 2>&1 | grep RESULT
}

cd "$root"
cargo build -q -p tv-app --example playcheck --features desktop
run
