#!/bin/bash
set -euo pipefail

tarball=${1:?usage: check-tarball.sh <tvbench tar.gz> <version> run|no-run}
version=${2:?usage: check-tarball.sh <tvbench tar.gz> <version> run|no-run}
mode=${3:-no-run}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tar -xzf "$tarball" -C "$work"
top=$work/tvbench-$version
status=0
bad() { echo "check-tarball: $*" >&2; status=1; }

for f in tvbench tvbench-bench LICENSE COPYING.LGPLv2.1 THIRD_PARTY_LICENSES; do
    [ -f "$top/$f" ] || bad "$f is missing from $tarball"
done

for bin in tvbench tvbench-bench; do
    [ -f "$top/$bin" ] || continue
    runpath=$(readelf -d "$top/$bin" | sed -n 's/.*(RUNPATH).*\[\(.*\)\]/\1/p')
    case ":$runpath:" in
        *':$ORIGIN/lib:'*) ;;
        *) bad "$bin has RUNPATH '$runpath', want \$ORIGIN/lib so it loads the bundled FFmpeg" ;;
    esac
    for lib in $(readelf -d "$top/$bin" | sed -n 's/.*(NEEDED).*\[\(lib\(av\|sw\)[a-z]*\.so\.[0-9]*\)\]/\1/p'); do
        if [ -f "$top/lib/$lib" ]; then
            echo "$bin: $lib is bundled"
        else
            bad "$bin needs $lib, not bundled in lib/"
        fi
    done
done

if [ "$mode" = run ]; then
    missing=$(env -u LD_LIBRARY_PATH ldd "$top/tvbench" | grep 'not found' || true)
    [ -z "$missing" ] || bad "unresolved libraries: $missing"
    for lib in $(env -u LD_LIBRARY_PATH ldd "$top/tvbench" | awk '/lib(av|sw)[a-z]*\.so/ {print $1 "=" $3}'); do
        case "${lib#*=}" in
            "$top"/lib/*) echo "tvbench loads ${lib%%=*} from the tarball" ;;
            *) bad "tvbench loads ${lib%%=*} from ${lib#*=}, not the tarball" ;;
        esac
    done
    out=$(env -u LD_LIBRARY_PATH "$top/tvbench" --version 2>&1) || bad "tvbench --version failed: $out"
    case "$out" in
        *"$version"*) echo "tvbench --version: $out" ;;
        *) bad "tvbench --version printed '$out'" ;;
    esac
fi

exit "$status"
