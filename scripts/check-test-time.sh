#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

baseline=scripts/test-time-baseline.txt

scan() {
    git ls-files 'crates/tv-app' 'crates/tv-core' 'crates/tv-providers' 'crates/tv-store' \
        | grep -E '\.rs$' | grep -E '/tests/|_tests\.rs$|/tests\.rs$' \
        | xargs grep -nP 'assert[a-z_]*!\(.*[<>]=?\s*[^;]*(Duration::from_\w+\(\s*[0-9]|\.as_(millis|secs)\(\)\s*[<>]=?\s*[0-9])' 2>/dev/null \
        | sed -E 's/^([^:]+):[0-9]+:\s*/\1: /' | sort -u
}

if [ "${1:-}" = "--update" ]; then
    scan > "$baseline"
    echo "wrote $(wc -l < "$baseline") entries to $baseline"
    exit 0
fi

new=$(scan | comm -23 - <(sort -u "$baseline"))
if [ -n "$new" ]; then
    echo "a test asserts a literal time bound. Assert on state or a counter, or derive the bound from a measurement in the same run:"
    echo "$new"
    exit 1
fi
gone=$(comm -13 <(scan) <(sort -u "$baseline") | wc -l)
echo "ok: no new literal time bounds in test asserts ($gone baseline entries already fixed, run --update to drop them)"
