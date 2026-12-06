#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
image="${TVBENCH_IMAGE:-$root/out/tvbench-pi5.img}"

cargo build --release -p tvbench-flash --manifest-path "$root/Cargo.toml"
tool="${CARGO_TARGET_DIR:-$root/target}/release/tvbench-flash"

if [ "$#" -eq 0 ]; then
    exec "$tool" list
fi

case "$1" in
    list | write)
        exec "$tool" "$@"
        ;;
    *)
        exec "$tool" write "$image" "$@"
        ;;
esac
