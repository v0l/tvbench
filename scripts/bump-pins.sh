#!/bin/bash
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

if [ "${1:-}" = "--help" ]; then
    cat <<'HELP'
usage: scripts/bump-pins.sh [dependency...]

With names (glasswork, lumina-video, hwmedia, sharebench) only those are bumped.
hwmedia follows the rev lumina-video pins, and a lumina-video bump moves it too.

Bumps every owned dependency to its remote head in chain order: hwmedia
first, then lumina-video, then glasswork. Refuses a dirty tree and a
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

remote_url() {
    if [ -n "${FAKE_REMOTE_DIR:-}" ]; then
        echo "file://${FAKE_REMOTE_DIR%/}/$1"
        return
    fi
    case "$1" in
        glasswork) echo https://github.com/v0l/glasswork ;;
        lumina-video) echo https://github.com/v0l/lumina-video.git ;;
        hwmedia) echo https://github.com/v0l/hwmedia ;;
        sharebench) echo https://github.com/v0l/sharebench ;;
    esac
}

remote_head() {
    git ls-remote "$(remote_url "$1")" refs/heads/main | cut -f1
}

current_rev() {
    scripts/check-pins.sh --rev "$1" 2>/dev/null || true
}

manifests_with() {
    grep -rl --include=Cargo.toml --exclude-dir=target --exclude-dir=vendor --exclude-dir=.git -E "$1" . || true
}

bump_manifest() {
    local file=$1 expr=$2 tmp
    tmp=$(mktemp)
    cp "$file" "$tmp"
    if ! sed -i -E "$expr" "$file"; then
        rm -f "$tmp"
        echo "bump-pins: sed failed on $file" >&2
        return 1
    fi
    if cmp -s "$file" "$tmp"; then
        rm -f "$tmp"
        echo "bump-pins: sed changed no rev in $file" >&2
        return 1
    fi
    rm -f "$tmp"
}

bump_glass() {
    local rev=$1 files file
    files=$(manifests_with '^glasswork(_[a-z]+)? = .*rev = "[0-9a-f]{7,40}"')
    if [ -z "$files" ]; then
        echo "bump-pins: no glasswork pin line found" >&2
        return 1
    fi
    for file in $files; do
        bump_manifest "$file" "/^glasswork(_[a-z]+)? = /s/rev = \"[0-9a-f]{7,40}\"/rev = \"$rev\"/" || return 1
    done
}

bump_lumina() {
    local rev=$1 files file
    files=$(manifests_with '^lumina-video(-[a-z]+)* = .*rev = "[0-9a-f]{7,40}"')
    if [ -z "$files" ]; then
        echo "bump-pins: no lumina-video pin line found" >&2
        return 1
    fi
    for file in $files; do
        bump_manifest "$file" "s|(^lumina-video(-[a-z]+)* = \{[^}]*rev = \")([0-9a-f]{7,40})(\")|\1$rev\4|" || return 1
    done
}

bump_sharebench() {
    local rev=$1 files file
    files=$(manifests_with '^sharebench = .*rev = "[0-9a-f]{7,40}"')
    if [ -z "$files" ]; then
        echo "bump-pins: no sharebench pin line found" >&2
        return 1
    fi
    for file in $files; do
        bump_manifest "$file" "/^sharebench = /s/rev = \"[0-9a-f]{7,40}\"/rev = \"$rev\"/" || return 1
    done
}

sync_hwmedia() {
    local rev=$1 files file
    files=$(manifests_with '^hwmedia = .*rev = "[0-9a-f]{7,40}"')
    for file in $files; do
        grep -E '^hwmedia = .*rev = "' "$file" | grep -qv "rev = \"$rev\"" || continue
        bump_manifest "$file" "/^hwmedia = /s/rev = \"[0-9a-f]{7,40}\"/rev = \"$rev\"/" || return 1
    done
}

checked=()
follow_hwmedia=""
for dep in ${@:-hwmedia lumina-video glasswork sharebench}; do
    if [ "$dep" = lumina-video ] || [ "$dep" = hwmedia ]; then
        follow_hwmedia=1
    fi
    if [ "$dep" = hwmedia ] && [ -n "$(scripts/check-pins.sh --chain-rev 2>/dev/null || true)" ]; then
        continue
    fi
    head=$(remote_head "$dep") || head=""
    if [ -z "$head" ]; then
        echo "bump-pins: could not read the remote head of $dep (no network?)" >&2
        exit 1
    fi
    cur=$(current_rev "$dep")
    echo "== $dep: ${cur:-none} -> ${head:0:7}"
    checked+=("$dep:$head")
    if [ "$cur" = "$head" ]; then
        echo "   already at the head"
        continue
    fi
    case "$dep" in
        glasswork) bump_glass "$head" || { echo "bump-pins: glasswork bump failed" >&2; exit 1; } ;;
        lumina-video) bump_lumina "$head" || { echo "bump-pins: lumina-video bump failed" >&2; exit 1; } ;;
        sharebench) bump_sharebench "$head" || { echo "bump-pins: sharebench bump failed" >&2; exit 1; } ;;
        hwmedia)
            echo "   hwmedia is reached through lumina-video: bump lumina-video first, it carries the hwmedia pin" >&2
            exit 1
            ;;
    esac
done

if [ -n "$follow_hwmedia" ]; then
    chain=$(scripts/check-pins.sh --chain-rev 2>/dev/null || true)
    if [ -n "$chain" ]; then
        echo "== hwmedia: the rev lumina-video pins is ${chain:0:7}"
        sync_hwmedia "$chain" || { echo "bump-pins: hwmedia bump failed" >&2; exit 1; }
        checked+=("hwmedia:$chain")
    fi
fi

echo "== re-resolving with cargo metadata"
cargo metadata --format-version 1 > /dev/null || { echo "bump-pins: cargo metadata failed" >&2; exit 1; }

echo "== pin diff"
git diff

for entry in "${checked[@]}"; do
    dep=${entry%%:*}
    expected=${entry#*:}
    resolved=$(scripts/check-pins.sh --rev "$dep" 2>/dev/null || true)
    if [ "$resolved" != "$expected" ]; then
        echo "bump-pins: $dep resolved rev ${resolved:-none} is not the remote head $expected after the bump" >&2
        exit 1
    fi
done

echo "== run scripts/ci-local once now"
echo "   (the bump changed dependency code: the whole suite must pass on the new pins)"
