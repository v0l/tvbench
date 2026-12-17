#!/bin/bash
set -euo pipefail

prefix=${1:?usage: bundle-ffmpeg.sh <ffmpeg prefix> <app dir> <strip or empty> <licence script>}
app=${2:?usage: bundle-ffmpeg.sh <ffmpeg prefix> <app dir> <strip or empty> <licence script>}
strip=${3:-}
licence_script=${4:?the lumina write-third-party-licenses.sh is needed}

mkdir -p "$app/lib"
for lib in "$prefix"/lib/lib*.so.*; do
    name=$(basename "$lib")
    case "$name" in
        *.so.[0-9]*.[0-9]*) continue ;;
    esac
    install -m 0644 "$(readlink -f "$lib")" "$app/lib/$name"
    if [ -n "$strip" ]; then
        "$strip" --strip-unneeded "$app/lib/$name"
    fi
done
install -m 0644 "$prefix/COPYING.LGPLv2.1" "$app/COPYING.LGPLv2.1"
bash "$licence_script" "$prefix" >"$app/THIRD_PARTY_LICENSES"
