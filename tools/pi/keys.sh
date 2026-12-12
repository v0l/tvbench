#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
delay=${1:?delay seconds}
shift
exec python3 "$here/uinput_keys.py" "$delay" "$@"
