#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

base=${1:-}
if [ -z "$base" ] || ! git rev-parse --verify -q "$base^{commit}" >/dev/null; then
    base=$(git merge-base HEAD main 2>/dev/null || git merge-base HEAD origin/main 2>/dev/null || echo HEAD)
fi
mapfile -t files < <({ git diff --name-only --diff-filter=d "$base"; git diff --name-only --diff-filter=d; git ls-files -o --exclude-standard; } | grep '\.rs$' | sort -u)
fail=0
for f in "${files[@]}"; do
    [ -f "$f" ] || continue
    if ! formatted=$(rustfmt --edition 2024 --emit stdout <"$f" 2>/dev/null); then
        echo "check-changed-format: $f does not parse" >&2
        fail=1
        continue
    fi
    if ! diff -u --label "$f" --label "$f (formatted)" "$f" <(printf '%s\n' "$formatted") >&2; then
        fail=1
    fi
done
exit "$fail"
