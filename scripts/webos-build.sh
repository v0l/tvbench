#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

target=armv7-unknown-linux-gnueabi
linker=${WEBOS_LINKER:-arm-linux-gnueabi-gcc}
max_glibc=${WEBOS_MAX_GLIBC:-2.39}
max_binary_mb=${WEBOS_MAX_BINARY_MB:-40}
libs_file=${WEBOS_LIBS_FILE:-$repo/scripts/webos-tv-libs.txt}
target_dir=${CARGO_TARGET_DIR:-$(mktemp -d /tmp/tvbench-webos.XXXXXX)}
fresh=${WEBOS_FRESH:-1}

if [ "$fresh" = 1 ] && [ -z "${CARGO_TARGET_DIR:-}" ]; then
    trap 'rm -rf "$target_dir"' EXIT
fi
if [ "$fresh" = 1 ] && [ -n "${CARGO_TARGET_DIR:-}" ]; then
    rm -rf "$target_dir/$target/release"
fi

command -v "$linker" >/dev/null || { echo "webos-build: $linker not found" >&2; exit 1; }
command -v readelf >/dev/null || { echo "webos-build: readelf not found" >&2; exit 1; }
rustup target add "$target" >/dev/null 2>&1 || true

export CARGO_TARGET_DIR=$target_dir
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_LINKER=$linker
export CC_armv7_unknown_linux_gnueabi=$linker

start=$(date +%s)
cargo build --release --locked --target "$target" -p tv-app --bin tvbench \
    --no-default-features --features webos
end=$(date +%s)

bin=$target_dir/$target/release/tvbench
out=${WEBOS_OUT:-$repo/target/webos}
mkdir -p "$out"
cp "$bin" "$out/tvbench"
arm-linux-gnueabi-strip "$out/tvbench" 2>/dev/null || strip --strip-all "$out/tvbench" 2>/dev/null || true
bin=$out/tvbench

size=$(stat -c %s "$bin")
echo "build time: $((end - start)) s"
echo "binary: $bin"
echo "size: $size bytes ($((size / 1024 / 1024)) MB)"
readelf -h "$bin" | grep -E "Class|Machine|Flags"

needed=$(readelf -d "$bin" | sed -n 's/.*(NEEDED).*Shared library: \[\(.*\)\]/\1/p' | sort -u)
echo "needed libraries:"
echo "$needed" | sed 's/^/  /'

fail=0
while IFS= read -r lib; do
    [ -z "$lib" ] && continue
    if ! grep -qxF "$lib" "$libs_file"; then
        echo "webos-build: needs $lib, which is not in $libs_file (the TV library list)" >&2
        fail=1
    fi
done <<<"$needed"

newest=$(readelf --dyn-syms -W "$bin" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
echo "newest glibc symbol version: ${newest:-none}"
if [ -n "$newest" ] && [ "$(printf '%s\n%s\n' "$newest" "$max_glibc" | sort -V | tail -1)" != "$max_glibc" ]; then
    echo "webos-build: needs glibc $newest, the TV has $max_glibc" >&2
    fail=1
fi

if [ "$size" -gt $((max_binary_mb * 1024 * 1024)) ]; then
    echo "webos-build: binary is over the $max_binary_mb MB budget" >&2
    fail=1
fi

[ "$fail" = 0 ] && echo "webos-build: ok"
exit "$fail"
