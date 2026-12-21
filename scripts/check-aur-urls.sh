#!/bin/bash
set -uo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

version=$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p}' Cargo.toml | head -1)
[ -n "$version" ] || { echo "check-aur-urls: no workspace version" >&2; exit 1; }
tag=v$version
workflow=.github/workflows/release.yml
xtask=tools/xtask/src/main.rs

pattern=$(grep -o 'join(format!("tvbench-{}-{}\.tar\.gz"' "$xtask" | head -1)
if [ -z "$pattern" ]; then
    echo "check-aur-urls: cannot find the tarball name format in $xtask" >&2
    exit 1
fi

fail=0
for arch in x86_64 aarch64; do
    url=$(grep -E "^ *${arch}-url:" "$workflow" | head -1 | sed -E 's/^ *[a-z0-9_]+-url: *//')
    if [ -z "$url" ]; then
        echo "check-aur-urls: no ${arch}-url in $workflow" >&2
        fail=1
        continue
    fi
    url=${url//'${{ github.repository }}'/v0l/tvbench}
    url=${url//'${{ github.ref_name }}'/$tag}
    url=${url//'${{ steps.ver.outputs.version }}'/$version}
    want="tvbench-${version}-linux-${arch}.tar.gz"
    got=${url##*/}
    dir=${url%/*}
    dir=${dir##*/}
    if [ "$got" != "$want" ]; then
        echo "check-aur-urls: ${arch} file is $got, xtask writes $want" >&2
        fail=1
    fi
    if [ "$dir" != "$tag" ]; then
        echo "check-aur-urls: ${arch} directory is $dir, the release tag is $tag" >&2
        fail=1
    fi
done
[ "$fail" = 0 ] && echo "check-aur-urls: ok, AUR urls name the files xtask writes for $version under tag $tag"
exit "$fail"
