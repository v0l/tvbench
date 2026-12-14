#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

base=${1:-}
if [ -z "$base" ] || ! git rev-parse --verify -q "$base^{commit}" >/dev/null; then
    base=$(git merge-base HEAD main 2>/dev/null || git merge-base HEAD origin/main 2>/dev/null || echo HEAD)
fi
mapfile -t files < <({ git diff --name-only --diff-filter=d "$base"; git diff --name-only --diff-filter=d; git ls-files -o --exclude-standard; } | grep '\.rs$' | sort -u)
[ "${#files[@]}" -gt 0 ] || exit 0
exec rustfmt --edition 2024 --check "${files[@]}"
