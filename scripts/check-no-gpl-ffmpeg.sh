#!/bin/bash
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
status=0

targets=()
for path in .github scripts Cargo.toml crates buildroot debian; do
    [ -e "$root/$path" ] && targets+=("$root/$path")
done

gpl_options='--enable-(gpl|nonfree|version3)|--enable-lib(x264|x265|fdk-aac|xvid)|build-license-(gpl|nonfree|version3)|BR2_PACKAGE_FFMPEG_(GPL|NONFREE)=y'
gpl_packages='apt(-get)? install[^#]*(libx264|libx265)|brew install[^#]*(x264|x265)'

hits=$(grep -rEn --include=Cargo.toml --include='*.yml' --include='*.yaml' --include='*.sh' --include='*.mk' --include='*.in' --include='*defconfig' \
    --exclude=check-no-gpl-ffmpeg.sh -e "$gpl_options" "${targets[@]}" || true)
if [ -n "$hits" ]; then
    printf '%s\n' "$hits" >&2
    echo "a GPL or nonfree FFmpeg option is enabled in the repo" >&2
    status=1
fi

hits=$(grep -rEn --exclude=check-no-gpl-ffmpeg.sh -e "$gpl_packages" "${targets[@]}" || true)
if [ -n "$hits" ]; then
    printf '%s\n' "$hits" >&2
    echo "a GPL codec library is installed by a workflow or script" >&2
    status=1
fi

if grep -rEn 'ffmpeg-next[^\n]*features[^\n]*"build' "$root/crates" --include=Cargo.toml; then
    echo "ffmpeg-next must link a shared FFmpeg, not build and link one statically" >&2
    status=1
fi

for prefix in "$@"; do
    for lib in "$prefix"/libavcodec.so* "$prefix"/libavformat.so* "$prefix"/lib/libavcodec.so* "$prefix"/lib/libavformat.so*; do
        [ -f "$lib" ] || continue
        found=$(strings -n 6 "$lib" | grep -E '^lib(avcodec|avformat) license: ' | head -n 1 || true)
        case "$found" in
            *"license: LGPL version 2.1 or later") echo "$lib: $found" ;;
            *)
                echo "$lib does not report LGPL 2.1 or later: '$found'" >&2
                status=1
                ;;
        esac
    done
done

exit $status
