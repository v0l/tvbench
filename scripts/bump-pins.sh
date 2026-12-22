#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

if [ "${1:-}" = "--help" ]; then
    cat <<'HELP'
usage: scripts/bump-pins.sh [dependency...]

With names (glass_bench, lumina-video, hwmedia) only those are bumped.

Bumps every owned dependency to its remote head in chain order: hwmedia
first, then lumina-video, then glass_bench. Refuses a dirty tree and a
committed [patch] override, prints the pin diff and re-resolves with
cargo metadata. Run scripts/ci-local once after the bump.
HELP
    exit 0
fi
# Prints the diff of the pins, re-resolves with cargo metadata, and leaves
# the tree ready for scripts/ci-local.

if ! git diff --quiet || ! git diff --cached --quiet; then
    echo "bump-pins: the tree is dirty, commit or stash first" >&2
    exit 1
fi

if [ -n "$(grep -rn '^\[patch\."https://github.com/v0l' --include=Cargo.toml . 2>/dev/null | grep -v vendor || true)" ]; then
    echo "bump-pins: a committed [patch] override exists, remove it first (check-pins forbids it)" >&2
    exit 1
fi

remote_head() {
    case "$1" in
        glass_bench) git ls-remote https://github.com/v0l/glass_bench refs/heads/main | cut -f1 ;;
        lumina-video) git ls-remote https://github.com/v0l/lumina-video.git refs/heads/main | cut -f1 ;;
        hwmedia) git ls-remote https://github.com/v0l/hwmedia refs/heads/main | cut -f1 ;;
    esac
}

current_rev() {
    scripts/check-pins.sh --rev "$1" 2>/dev/null || true
}

bump_glass() {
    local rev=$1
    sed -i -E "/^glass_bench(_core|_render|_ui|_widgets)? = /s/rev = \"[0-9a-f]{7,40}\"/rev = \"$rev\"/" Cargo.toml
}

bump_lumina() {
    local rev=$1
    sed -i -E "s|(lumina-video-core = \{[^}]*rev = \")([0-9a-f]{7,40})(\"|\2$rev\3|" Cargo.toml crates/tv-core/Cargo.toml crates/tv-app/Cargo.toml
}

for dep in ${@:-hwmedia lumina-video glass_bench}; do
    head=$(remote_head "$dep")
    if [ -z "$head" ]; then
        echo "bump-pins: could not read the remote head of $dep (no network?)" >&2
        exit 1
    fi
    cur=$(current_rev "$dep")
    echo "== $dep: ${cur:-none} -> ${head:0:7}"
    if [ "$cur" = "$head" ]; then
        echo "   already at the head"
        continue
    fi
    case "$dep" in
        glass_bench) bump_glass "$head" ;;
        lumina-video) bump_lumina "$head" ;;
        hwmedia)
            echo "   hwmedia is reached through lumina-video: bump lumina-video first, it carries the hwmedia pin" >&2
            exit 1
            ;;
    esac
done

echo "== re-resolving with cargo metadata"
cargo metadata --format-version 1 > /dev/null || { echo "bump-pins: cargo metadata failed" >&2; exit 1; }

echo "== pin diff"
git diff -- Cargo.toml crates/tv-core/Cargo.toml crates/tv-app/Cargo.toml Cargo.lock

echo "== run scripts/ci-local once now"
echo "   (the bump changed dependency code: the whole suite must pass on the new pins)"