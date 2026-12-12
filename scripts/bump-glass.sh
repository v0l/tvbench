#!/bin/bash
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
rev=${1:-}
if [ -z "$rev" ]; then
    rev=$(git ls-remote https://github.com/v0l/glass_bench HEAD | cut -f1)
fi
if ! [[ "$rev" =~ ^[0-9a-f]{40}$ ]]; then
    echo "bump-glass: rev must be a full 40 character sha, got '$rev'" >&2
    exit 1
fi
sed -i -E "/^glass_bench_(core|render|ui|widgets) = /s/rev = \"[0-9a-f]+\"/rev = \"$rev\"/" Cargo.toml
cargo update -p glass_bench_core -p glass_bench_render -p glass_bench_ui -p glass_bench_widgets
grep -n 'glass_bench' Cargo.toml
grep -n 'glass_bench' Cargo.lock
