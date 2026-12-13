#!/bin/bash
set -uo pipefail

host=${1:-}
case "$host" in
    "" | -* | *[!A-Za-z0-9.-]*)
        echo "usage: avr-status.sh <host>" >&2
        exit 2
        ;;
esac

nc_bin=${AVR_NC:-nc}
reply=$(printf 'MS?\r' | timeout 4 "$nc_bin" -w 3 "$host" 23 2>/dev/null | tr -d '\r' | head -1)
if [ -z "$reply" ]; then
    echo "avr-status: no answer from $host" >&2
    exit 1
fi
echo "$reply"
