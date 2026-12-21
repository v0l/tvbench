#!/bin/bash
set -uo pipefail

bin=${1:?usage: check-os-binary.sh BINARY os|plain}
want=${2:?usage: check-os-binary.sh BINARY os|plain}

fail=0
for m in nmcli tvbench-cec tvbench-apt-helper; do
    hits=$(strings -a "$bin" | grep -- "$m")
    if [ -n "$hits" ]; then
        found=yes
    else
        found=no
    fi
    echo "check-os-binary: $bin contains $m: $found (want $want)"
    if [ "$want:$found" = plain:yes ]; then
        printf '%s\n' "$hits" | head -5 | cut -c1-200 | sed 's/^/check-os-binary:   /'
    fi
    case "$want:$found:$m" in
        plain:yes:*) fail=1 ;;
        os:no:nmcli | os:no:tvbench-cec) fail=1 ;;
    esac
done
exit "$fail"
