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
    printf '%s\n' "${header-$read_only}" "$body" >"$dir/$name"
}

read_only=$'permissions:\n  contents: read\njobs:'
sha=11d5960a326750d5838078e36cf38b85af677262

expect_fail() {
    local dir=$1 want=$2
    out=$(run "$dir"); rc=$?
    if [ "$rc" = 0 ] || ! grep -q -- "$want" <<<"$out"; then
        echo "test-workflow-pins: $(basename "$dir") did not fire: $out" >&2
        fail=1
    fi
}

expect_ok() {
    local dir=$1
    out=$(run "$dir"); rc=$?
    if [ "$rc" != 0 ]; then
        echo "test-workflow-pins: $(basename "$dir") failed: $out" >&2
        fail=1
    fi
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

for ref in v2 stable main 11d5960 "v2 # $sha"; do
    d=$tmp/action-tag-${ref%% *}-${#ref}
    make "$d" ci.yml "      - uses: owner/action@$ref"
    expect_fail "$d" 'is not pinned to a full commit sha'
done

d=$tmp/action-named-step
make "$d" ci.yml $'      - name: Publish\n        uses: owner/action@v1'
expect_fail "$d" 'is not pinned to a full commit sha'

d=$tmp/action-quoted
make "$d" ci.yml '      - uses: "owner/action@v1"'
expect_fail "$d" 'is not pinned to a full commit sha'

d=$tmp/action-no-version
make "$d" ci.yml "      - uses: owner/action@$sha"
expect_fail "$d" 'has no comment naming the version'

d=$tmp/action-sha
make "$d" ci.yml "      - uses: owner/action@$sha # v4"$'\n      - uses: ./.github/actions/linux-deps'
expect_ok "$d"

d=$tmp/composite/workflows
make "$d" ci.yml '      - uses: ./.github/actions/thing'
header='' make "$tmp/composite/actions/thing" action.yml '    - uses: owner/action@v2'
expect_fail "$d" 'thing/action.yml:2: owner/action@v2 is not pinned'

d=$tmp/write-for-every-job
header=$'permissions:\n  contents: write\njobs:' make "$d" ci.yml '  a:'
expect_fail "$d" 'grants write to every job'

d=$tmp/write-all
header=$'permissions: write-all\njobs:' make "$d" ci.yml '  a:'
expect_fail "$d" 'grants write to every job'

d=$tmp/no-permissions
header='jobs:' make "$d" ci.yml '  a:'
expect_fail "$d" 'has no workflow level permissions'

d=$tmp/write-for-one-job
make "$d" ci.yml $'  release:\n    permissions:\n      contents: write'
expect_ok "$d"

out=$(WORKFLOWS_DIR="$repo/.github/workflows" "$repo/scripts/check-workflow-pins.sh" 2>&1); rc=$?
if [ "$rc" != 0 ]; then
    echo "test-workflow-pins: the repo workflows failed: $out" >&2
    fail=1
fi

[ "$fail" = 0 ] && echo "test-workflow-pins: ok"
exit "$fail"
