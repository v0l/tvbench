#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

tool_rev=$(sed -n '/^\[workspace.metadata.dupcheck\]/,/^$/p' Cargo.toml | grep -m1 '^rev' | cut -d'"' -f2)
[ -n "$tool_rev" ] || { echo "check-duplicates: no dupcheck rev in Cargo.toml" >&2; exit 1; }
cargo_home=${CARGO_HOME:-$HOME/.cargo}
tool_root=${DUPCHECK_TOOL_ROOT:-$cargo_home/dupcheck-$tool_rev}
bin=$tool_root/bin/dupcheck
if [ ! -x "$bin" ]; then
    cargo install -q --locked --git https://github.com/v0l/glass_bench --rev "$tool_rev" dupcheck --root "$tool_root" 2>&1 || { echo "check-duplicates: install failed" >&2; exit 1; }
fi

deps_glass=$(scripts/check-pins.sh --rev glass_bench)
lumina=$(scripts/check-pins.sh --rev lumina-video)
hwmedia=$(scripts/check-pins.sh --rev hwmedia)
checkout() {
    local rev=$1 name=$2 dir
    dir=$(ls -d "$cargo_home"/git/checkouts/"$name"-*/"${rev:0:7}" 2>/dev/null | head -1)
    if [ -z "$dir" ]; then
        cargo fetch -q --locked 2>/dev/null
        dir=$(ls -d "$cargo_home"/git/checkouts/"$name"-*/"${rev:0:7}" 2>/dev/null | head -1)
    fi
    echo "$dir"
}

deps=""
glass=$(checkout "$deps_glass" glass_bench)
[ -n "$glass" ] && deps="$deps:$glass/core/src:$glass/render/src:$glass/ui/src:$glass/widgets/src"
lumina=$(checkout "$lumina" lumina-video)
[ -n "$lumina" ] && deps="$deps:$lumina/crates/lumina-video-core/src"
hwmedia=$(checkout "$hwmedia" hwmedia)
[ -n "$hwmedia" ] && deps="$deps:$hwmedia/crates"
export DUPCHECK_DEPS=${deps#:}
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
