#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
fail=0
bad() { echo "check-docs: $*" >&2; fail=1; }

mapfile -t texts < <(find docs -type f -name '*.md' | sort)
mapfile -t everything < <(find docs -type f | sort)

for f in "${texts[@]}" README.md; do
    if LC_ALL=C grep -qP '\xe2\x80[\x93\x94]' "$f"; then
        LC_ALL=C grep -nP '\xe2\x80[\x93\x94]' "$f" | head -3 | while IFS= read -r line; do
            echo "check-docs: $f: dash: ${line:0:80}" >&2
        done
        fail=1
    fi
done

for f in "${texts[@]}"; do
    lines=$(wc -l <"$f")
    [ "$lines" -gt 200 ] && bad "$f has $lines lines, the limit is 200"
    [ "$f" = docs/status.md ] && continue
    for word in 'Run [0-9]' '\bround\b' 'Issue [0-9]' 'issue #[0-9]' 'verified on' 'UNVERIFIED'; do
        if grep -niE "$word" "$f" | grep -viE 'not verified on hardware' >/dev/null; then
            grep -niE "$word" "$f" | grep -viE 'not verified on hardware' | head -3 | while IFS= read -r line; do
                echo "check-docs: $f: banned '$word': ${line:0:80}" >&2
            done
            fail=1
        fi
    done
done

for f in "${texts[@]}" README.md; do
    dir=$(dirname "$f")
    while IFS= read -r target; do
        target=${target%%#*}
        target=${target%% *}
        case "$target" in
            "" | http://* | https://* | mailto:*) continue ;;
        esac
        [ -e "$dir/$target" ] || bad "$f: link does not resolve: $target"
    done < <(grep -oP '\]\(\K[^)]+' "$f")
done

for f in "${everything[@]}"; do
    case "$f" in
        *.md) continue ;;
    esac
    size=$(stat -c %s "$f")
    case "$f" in
        *.png | *.jpg | *.jpeg | *.gif | *.webp)
            [ "$size" -gt 512000 ] && bad "$f is $size bytes, images under docs are limited to 500 KB"
            ;;
    esac
done

for f in "${everything[@]}"; do
    [ "$f" = docs/README.md ] && continue
    name=${f#docs/}
    case "$f" in
        *.md) grep -qF "($name)" docs/README.md || bad "$f is not linked from docs/README.md" ;;
        *)
            found=0
            for m in "${texts[@]}" README.md; do
                dir=$(dirname "$m")
                rel=$(realpath --relative-to="$dir" "$f")
                grep -qF "($rel)" "$m" && found=1 && break
            done
            [ "$found" = 1 ] || bad "$f is not linked from any document"
            ;;
    esac
done

for lib in crates/tv-app/src/lib.rs crates/tv-core/src/lib.rs; do
    while IFS= read -r mod; do
        grep -qF "\`$mod\`" docs/os-feature.md || bad "docs/os-feature.md does not list the gated module $mod"
    done < <(grep -A1 '^#\[cfg(.*feature = "os"' "$lib" | sed -n 's/^pub mod \([a-z_0-9]*\);.*/\1/p' | sort -u)
done

[ "$fail" = 0 ] && echo "check-docs: ok"
exit "$fail"
