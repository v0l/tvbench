#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

cargo build -q -p dupcheck --release 2>&1 || { echo "check-duplicates: build failed" >&2; exit 1; }
bin=${CARGO_TARGET_DIR:-target}/release/dupcheck
[ -x "$bin" ] || bin=$(cargo metadata --format-version 1 --no-deps 2>/dev/null | grep -o '"target_directory":"[^"]*"' | cut -d'"' -f4)/release/dupcheck

rev=$(grep -m1 'glass_bench_core' Cargo.toml | grep -o 'rev = "[0-9a-f]*"' | cut -d'"' -f2)
glass=$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/git/checkouts/glass_bench-*/"${rev:0:7}" 2>/dev/null | head -1)
[ -n "$glass" ] && export DUPCHECK_GLASS="$glass/crates"
[ -n "${glass:-}" ] && [ ! -d "$glass/crates" ] && export DUPCHECK_GLASS="$glass"
export DUPCHECK_ROOT="$repo"

case "${1:-}" in
    --changed)
        base=$(git merge-base HEAD main 2>/dev/null || echo HEAD)
        mapfile -t files < <({ git diff --name-only "$base"; git diff --name-only; git ls-files -o --exclude-standard; } | grep '\.rs$' | sort -u)
        exec "$bin" --changed "${files[@]}"
        ;;
    --report) exec "$bin" report "${2:-20}" ;;
    --shrink) exec "$bin" shrink ;;
    --init) exec "$bin" init ;;
    "") exec "$bin" check ;;
    *) echo "usage: scripts/check-duplicates.sh [--changed|--report [N]|--shrink]" >&2; exit 2 ;;
esac
