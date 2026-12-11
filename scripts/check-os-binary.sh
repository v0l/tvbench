#!/bin/bash
set -uo pipefail

bin=${1:?usage: check-os-binary.sh BINARY os|plain}
want=${2:?usage: check-os-binary.sh BINARY os|plain}

fail=0
for m in nmcli tvbench-cec tvbench-apt-helper; do
    if [ "$(strings -a "$bin" | grep -c -- "$m")" -gt 0 ]; then
        found=yes
    else
        found=no
    fi
    echo "check-os-binary: $bin contains $m: $found (want $want)"
    case "$want:$found:$m" in
        plain:yes:*) fail=1 ;;
        os:no:nmcli | os:no:tvbench-cec) fail=1 ;;
    esac
done
exit "$fail"
