#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail=0

setup() {
    rm -rf "$tmp/r"
    mkdir -p "$tmp/r/scripts" "$tmp/r/src"
    cp "$repo/scripts/check-changed-format.sh" "$tmp/r/scripts/"
    printf 'pub mod child;\nfn root() {}\n' >"$tmp/r/src/lib.rs"
    printf 'fn   child(  ) {  }\n' >"$tmp/r/src/child.rs"
    git -C "$tmp/r" init -q -b main
    git -C "$tmp/r" -c user.email=t@t -c user.name=t add -A
    git -C "$tmp/r" -c user.email=t@t -c user.name=t commit -q -m base
    git -C "$tmp/r" checkout -q -b work
}

run() {
    (cd "$tmp/r" && scripts/check-changed-format.sh >"$tmp/out" 2>&1)
}

expect() {
    local name=$1 want=$2
    run
    local got=$?
    if [ "$want" = pass ] && [ "$got" != 0 ]; then
        echo "test-changed-format: $name should pass, exit $got" >&2
        cat "$tmp/out" >&2
        fail=1
    fi
    if [ "$want" = fail ] && [ "$got" = 0 ]; then
        echo "test-changed-format: $name should fail" >&2
        fail=1
    fi
}

setup
printf 'pub mod child;\nfn root() {}\nfn more() {}\n' >"$tmp/r/src/lib.rs"
expect "a changed mod root with an unformatted untouched child" pass

setup
printf 'pub mod child;\nfn   root(  ) {}\n' >"$tmp/r/src/lib.rs"
expect "a changed file that is unformatted" fail

setup
printf 'fn   child(  ) {  }\nfn   more(  ) {}\n' >"$tmp/r/src/child.rs"
expect "a changed child that is unformatted" fail

setup
printf 'fn child() {}\n' >"$tmp/r/src/child.rs"
expect "a changed child that is formatted" pass

setup
printf 'fn broken( {\n' >"$tmp/r/src/child.rs"
expect "a changed file that does not parse" fail

setup
printf 'fn   fresh(  ) {}\n' >"$tmp/r/src/new.rs"
expect "a new untracked file that is unformatted" fail

setup
expect "no changes" pass

[ "$fail" = 0 ] && echo "test-changed-format: ok"
exit "$fail"
