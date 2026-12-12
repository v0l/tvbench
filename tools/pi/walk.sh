#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
delay=${DELAY:-1.4}
log=${LOG:-/tmp/walk.log}
start=$(wc -l < "$log")
python3 "$here/uinput_keys.py" "$delay" "$@"
sleep 1.5
tail -n +$((start + 1)) "$log" | grep -a "focus screen=" | sed -E 's/^[^ ]+ INFO [^ ]+ \[main\] //'
