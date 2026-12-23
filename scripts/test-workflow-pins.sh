#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail=0

run() {
    local dir=$1
    WORKFLOWS_DIR="$dir" "$repo/scripts/check-workflow-pins.sh" 2>&1
    return $?
}

make() {
    local dir=$1 name=$2 body=$3
    mkdir -p "$dir"
    printf '%s\n' "$body" >"$dir/$name"
}

d=$tmp/ok
make "$d" ci.yml $'      - run: |\n          curl -fsSL -o x.tar.xz https://example.com/v1/x.tar.xz\n          echo "abc  x.tar.xz" | sha256sum -c -\n          echo "${{ github.ref }}"'
out=$(run "$d"); rc=$?
if [ "$rc" != 0 ]; then
    echo "test-workflow-pins: pinned file failed: $out" >&2
    fail=1
fi

d=$tmp/pwsh
make "$d" ci.yml $'      - run: |\n          Invoke-WebRequest -Uri \'https://example.com/autobuild-2026-01-01/x.zip\' -OutFile x.zip\n          $got = (Get-FileHash -Algorithm SHA256 -Path x.zip).Hash\n          if ($got -ne $want) { throw "bad" }'
out=$(run "$d"); rc=$?
if [ "$rc" != 0 ]; then
    echo "test-workflow-pins: pinned PowerShell file failed: $out" >&2
    fail=1
fi

d=$tmp/unpinned
make "$d" ci.yml $'      - run: |\n          curl -sL -o x.zip https://example.com/v1/x.zip'
out=$(run "$d"); rc=$?
if [ "$rc" = 0 ] || ! grep -q "has no sha256 check" <<<"$out"; then
    echo "test-workflow-pins: unpinned download did not fire: $out" >&2
    fail=1
fi

d=$tmp/latest
make "$d" ci.yml $'      - run: |\n          curl -fsSL -o x.zip https://example.com/releases/download/latest/x.zip'
out=$(run "$d"); rc=$?
if [ "$rc" = 0 ] || ! grep -q "moving 'latest' tag" <<<"$out"; then
    echo "test-workflow-pins: latest tag did not fire: $out" >&2
    fail=1
fi

out=$(WORKFLOWS_DIR="$repo/.github/workflows" "$repo/scripts/check-workflow-pins.sh" 2>&1); rc=$?
if [ "$rc" != 0 ]; then
    echo "test-workflow-pins: the repo workflows failed: $out" >&2
    fail=1
fi

[ "$fail" = 0 ] && echo "test-workflow-pins: ok"
exit "$fail"
