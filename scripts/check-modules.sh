#!/bin/bash
set -uo pipefail
target=${1:-${TVBENCH_BUILD_DIR:-/mnt/data/cargo-target/tvbench-buildroot}/output-pi5/target}
kmod_bin=$target/usr/bin/kmod
[ -x "$kmod_bin" ] || kmod_bin=$target/bin/kmod
fail=0
errf=$(mktemp)
trap 'rm -f "$errf"' EXIT
bad() { echo "check-modules: $*" >&2; fail=1; }

[ -f "$kmod_bin" ] || { echo "check-modules: no kmod in $target" >&2; exit 1; }
features=$(strings "$kmod_bin" | grep -oE '[+-](ZSTD|XZ|ZLIB|GZ)' | sort -u | tr '\n' ' ')
echo "image kmod features: $features"

moddirs=("$target"/lib/modules/*/)
[ -d "${moddirs[0]}" ] || { echo "check-modules: no lib/modules in $target" >&2; exit 1; }

for dir in "${moddirs[@]}"; do
    dir=${dir%/}
    version=$(basename "$dir")
    mods=$(find "$dir" -name '*.ko' -o -name '*.ko.*' | sort)
    count=$(echo "$mods" | grep -c . || true)
    echo "$version: $count modules"
    [ "$count" -gt 0 ] || bad "$version has no modules"

    for ext in xz zst gz; do
        n=$(echo "$mods" | grep -c "\.ko\.$ext$" || true)
        [ "$n" -gt 0 ] || continue
        case $ext in xz) flag=XZ ;; zst) flag=ZSTD ;; gz) flag=ZLIB ;; esac
        if ! echo "$features" | grep -q "+$flag"; then
            bad "$n modules are .ko.$ext but the image kmod has -$flag, so it cannot read them (first: ${dir#$target/}/$(echo "$mods" | grep "\.ko\.$ext$" | head -1 | sed "s|$dir/||"))"
        fi
    done

    plain=$(echo "$mods" | grep '\.ko$' || true)
    if [ -n "$plain" ]; then
        notelf=0
        while IFS= read -r m; do
            [ "$(head -c 4 "$m" | od -An -c | tr -d ' ')" = '177ELF' ] || { bad "not an ELF: ${m#$target/}"; notelf=1; }
        done <<< "$plain"
        if command -v modinfo >/dev/null; then
            echo "$plain" | xargs -n 200 modinfo -F vermagic >/dev/null 2>"$errf" || bad "modinfo cannot read some modules: $(head -3 "$errf")"
        fi
    fi

    [ -f "$dir/modules.dep" ] || bad "$version has no modules.dep"
    missing=0
    while IFS=: read -r mod deps; do
        for f in $mod $deps; do
            [ -f "$dir/$f" ] || { bad "modules.dep names $f which does not exist"; missing=$((missing + 1)); }
            [ "$missing" -lt 5 ] || break 2
        done
    done < "$dir/modules.dep"

    for need in vc4 v3d drm_dma_helper; do
        grep -qE "/$need\.ko(\.[a-z]+)?:" "$dir/modules.dep" || bad "$need is not in modules.dep"
    done
done

[ "$fail" = 0 ] && echo "check-modules: ok"
exit "$fail"
