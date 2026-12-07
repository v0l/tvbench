#!/bin/bash
set -euo pipefail

board=${1:-pi5}
repo=$(cd "$(dirname "$0")/.." && pwd)
work=${TVBENCH_BUILD_DIR:-/mnt/data/cargo-target/tvbench-buildroot}
images=${TVBENCH_IMAGES:-$work/output-$board/images}
out=${TVBENCH_BUNDLE_OUT:-$repo/out}
rauc=${RAUC:-rauc}
key=${TVBENCH_RAUC_KEY:-$repo/keys/dev/dev.key}
cert=${TVBENCH_RAUC_CERT:-$repo/keys/dev/dev.crt}
version=${TVBENCH_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml" | head -1)}
compatible=tvbench-$board

if [ "${TVBENCH_RELEASE:-0}" = 1 ]; then
    case "$key $cert" in
        *keys/dev/*) echo "build-bundle: a release bundle cannot use the development key" >&2; exit 1 ;;
    esac
    if [ -z "${TVBENCH_RAUC_KEY:-}" ] || [ -z "${TVBENCH_RAUC_CERT:-}" ]; then
        echo "build-bundle: set TVBENCH_RAUC_KEY and TVBENCH_RAUC_CERT for a release" >&2
        exit 1
    fi
fi

for f in rootfs.squashfs boot.vfat; do
    [ -f "$images/$f" ] || { echo "build-bundle: $images/$f is missing, build the image first" >&2; exit 1; }
done
command -v "$rauc" > /dev/null || { echo "build-bundle: rauc not found, set RAUC=/path/to/rauc" >&2; exit 1; }

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp --sparse=always "$images/rootfs.squashfs" "$images/boot.vfat" "$stage/"
cat > "$stage/manifest.raucm" <<EOF
[update]
compatible=$compatible
version=$version

[bundle]
format=verity

[image.rootfs]
filename=rootfs.squashfs

[image.boot]
filename=boot.vfat
EOF

mkdir -p "$out"
bundle=$out/tvbench-$board.raucb
rm -f "$bundle"
"$rauc" bundle --cert="$cert" --key="$key" "$stage" "$bundle"
echo "bundle: $bundle $(stat -c %s "$bundle") bytes version $version signed with $cert"
