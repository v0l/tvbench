#!/bin/bash
set -euo pipefail

version=0.7.3
case "$(uname -m)" in
    x86_64) arch=x86_64 sha256=4cc59a6d4a3a1835eaea7d7f789b0de3be3eb7e7f8feb01436bc6a434120c9ae ;;
    *) echo "webos-ares: no pinned ares-cli-rs build for $(uname -m), put ares-package on PATH" >&2; exit 1 ;;
esac

if command -v ares-package >/dev/null && ares-package --help 2>&1 | grep -q 'APP_DIR'; then
    command -v ares-package
    exit 0
fi

if [ -n "${TVBENCH_TARGET_ROOT:-}" ]; then
    root=$TVBENCH_TARGET_ROOT/tools
elif [ -d /mnt/data/cargo-target ]; then
    root=/mnt/data/cargo-target/tools
else
    root=${XDG_CACHE_HOME:-$HOME/.cache}/tvbench/tools
fi
name=ares-cli-rs-v$version-linux-$arch
bin=$root/$name/ares-package
if [ ! -x "$bin" ]; then
    mkdir -p "$root"
    curl -fsSL -o "$root/$name.tar.gz" \
        "https://github.com/webosbrew/ares-cli-rs/releases/download/v$version/$name.tar.gz"
    echo "$sha256  $root/$name.tar.gz" | sha256sum -c - >&2
    tar -xzf "$root/$name.tar.gz" -C "$root"
    rm -f "$root/$name.tar.gz"
fi
echo "$bin"
