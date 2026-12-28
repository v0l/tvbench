#!/bin/bash
set -euo pipefail

arch=${1:?usage: make-sysroot.sh arm64|armel DIR}
dir=${2:?usage: make-sysroot.sh arm64|armel DIR}
suite=${TVBENCH_SYSROOT_SUITE:-trixie}
mirror=${TVBENCH_DEBIAN_MIRROR:-http://deb.debian.org/debian}

case "$arch" in
    arm64)
        multi=aarch64-linux-gnu
        packages=(libasound2-dev libpipewire-0.3-dev libavformat-dev libavcodec-dev libavutil-dev libswscale-dev libswresample-dev
            libavdevice-dev libavfilter-dev libudev-dev libdrm-dev libvulkan-dev libglib2.0-dev libc6-dev
            libgcc-s1 libstdc++-14-dev libseat-dev libxkbcommon-dev libwayland-dev
            libdav1d-dev libxml2-dev libgnutls28-dev)
        ;;
    armel)
        multi=arm-linux-gnueabi
        suite=${TVBENCH_SYSROOT_SUITE:-bullseye}
        mirror=${TVBENCH_DEBIAN_MIRROR:-http://archive.debian.org/debian}
        packages=(libasound2-dev libc6-dev libgcc-s1)
        ;; 
    *) echo "make-sysroot: unknown arch $arch" >&2; exit 2 ;;
esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/state/lists/partial" "$work/cache/archives/partial" "$dir"
: > "$work/status"
echo "deb [arch=$arch trusted=yes] $mirror $suite main" > "$work/sources.list"
apt_opts=(-o Dir::State="$work/state" -o Dir::State::status="$work/status" -o Dir::Cache="$work/cache"
    -o Dir::Etc::sourcelist="$work/sources.list" -o Dir::Etc::sourceparts=/nonexistent
    -o APT::Architecture="$arch" -o APT::Architectures="$arch" -o Debug::NoLocking=1
    -o Acquire::Check-Valid-Until=false)

apt-get "${apt_opts[@]}" -qq update
apt-get "${apt_opts[@]}" -qq install -y -d --no-install-recommends "${packages[@]}"
for f in "$work"/cache/archives/*.deb; do
    dpkg-deb -x "$f" "$dir"
done

while IFS= read -r -d '' link; do
    target=$(readlink "$link")
    case "$target" in
        /*)
            here=$(dirname "$link")
            rel=$(realpath -m --relative-to="$here" "$dir$target")
            ln -sfn "$rel" "$link"
            ;;
    esac
done < <(find "$dir" -type l -print0)

[ -e "$dir/lib" ] || ln -s usr/lib "$dir/lib"

if [ "$arch" = armel ]; then
    echo "sysroot: $dir"
    exit 0
fi

ff=$dir/usr/include/ffmpeg-$arch
for d in libavcodec libavformat libavutil libswscale libswresample libavdevice libavfilter; do
    mkdir -p "$ff/$d"
    for f in "$dir/usr/include/$d/"* "$dir/usr/include/$multi/$d/"*; do
        [ -e "$f" ] && ln -sf "$f" "$ff/$d/$(basename "$f")"
    done
done
for pc in "$dir/usr/lib/$multi/pkgconfig"/lib{avcodec,avformat,avutil,swscale,swresample,avdevice,avfilter}.pc; do
    sed -i "s#^Cflags:.*#Cflags: -I/usr/include/ffmpeg-$arch#" "$pc"
done
echo "sysroot: $dir"
