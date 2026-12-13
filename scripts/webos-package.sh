#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

app_id=${WEBOS_APP_ID:-org.tvbench.app}
bin=${WEBOS_BIN:-$repo/target/webos/tvbench}
out=${WEBOS_PKG_OUT:-$repo/target/webos}
max_file_mb=${WEBOS_MAX_FILE_MB:-48}
max_ipk_mb=${WEBOS_MAX_IPK_MB:-30}

version=${WEBOS_VERSION:-$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p}' Cargo.toml | head -1)}
[ -n "$version" ] || { echo "webos-package: no workspace version" >&2; exit 1; }
[ -f "$bin" ] || { echo "webos-package: $bin not found, run scripts/webos-build.sh first" >&2; exit 1; }
command -v ar >/dev/null && command -v tar >/dev/null && command -v readelf >/dev/null \
    || { echo "webos-package: needs ar, tar and readelf" >&2; exit 1; }

machine=$(readelf -h "$bin" | sed -n 's/^ *Machine: *//p')
case "$machine" in
    ARM) ;;
    *) echo "webos-package: $bin is $machine, the TV needs 32 bit ARM" >&2; exit 1 ;;
esac

work=$(mktemp -d /tmp/tvbench-ipk.XXXXXX)
trap 'rm -rf "$work"' EXIT

app=$work/data/usr/palm/applications/$app_id
mkdir -p "$app" "$work/control"
install -m 0755 "$bin" "$app/tvbench"
icons=${WEBOS_ICON_DIR:-$repo/target/webos/icons}
if [ ! -s "$icons/splash.png" ] || [ ! -s "$icons/icon.png" ] || [ ! -s "$icons/largeIcon.png" ]; then
    "$repo/scripts/webos-icons.sh" "$icons"
fi
cp "$icons/icon.png" "$icons/largeIcon.png" "$icons/splash.png" "$app/"

if [ -n "${WEBOS_FFMPEG:-}" ]; then
    mkdir -p "$app/lib"
    for lib in "$WEBOS_FFMPEG"/lib/lib*.so.*; do
        name=$(basename "$lib")
        case "$name" in
            *.so.[0-9]*.[0-9]*) continue ;;
        esac
        install -m 0644 "$(readlink -f "$lib")" "$app/lib/$name"
        [ -n "${WEBOS_STRIP:-}" ] && "$WEBOS_STRIP" --strip-unneeded "$app/lib/$name"
    done
    install -m 0644 "$WEBOS_FFMPEG/COPYING.LGPLv2.1" "$app/COPYING.LGPLv2.1"
    bash "${WEBOS_LICENCE_SCRIPT:?WEBOS_LICENCE_SCRIPT must name the lumina write-third-party-licenses.sh}" \
        "$WEBOS_FFMPEG" >"$app/THIRD_PARTY_LICENSES"
fi

jq -n --arg id "$app_id" --arg version "$version" '{
    id: $id,
    version: $version,
    vendor: "tvbench",
    type: "native",
    main: "tvbench",
    title: "tvbench",
    icon: "icon.png",
    largeIcon: "largeIcon.png",
    splashBackground: "splash.png",
    noSplashOnLaunch: false
}' >"$app/appinfo.json"

size_kb=$(du -sk "$work/data" | cut -f1)
cat >"$work/control/control" <<EOF
Package: $app_id
Version: $version
Section: misc
Priority: optional
Architecture: arm
Installed-Size: $size_kb
Maintainer: tvbench <tvbench@localhost>
Description: tvbench media centre
Source: {"id":"$app_id","version":"$version","type":"native"}
EOF

tar_opts=(--owner=0 --group=0 --numeric-owner --sort=name --mtime=@0)
printf '2.0\n' >"$work/debian-binary"
tar "${tar_opts[@]}" -C "$work/control" -czf "$work/control.tar.gz" ./control
tar "${tar_opts[@]}" -C "$work/data" -czf "$work/data.tar.gz" .

mkdir -p "$out"
ipk=$out/${app_id}_${version}_arm.ipk
rm -f "$ipk"
(cd "$work" && ar rcD "$ipk" debian-binary control.tar.gz data.tar.gz)

echo "packager: hand built ipk (ar of debian-binary, control.tar.gz, data.tar.gz), ares-package not used"
echo "ipk: $ipk"
echo "size: $(stat -c %s "$ipk") bytes"
ar t "$ipk" | sed 's/^/  member: /'

fail=0
if [ "$(ar t "$ipk" | tr '\n' ' ')" != "debian-binary control.tar.gz data.tar.gz " ]; then
    echo "webos-package: ipk members are wrong" >&2
    fail=1
fi
while IFS= read -r -d '' f; do
    if [ "$(stat -c %s "$f")" -gt $((max_file_mb * 1024 * 1024)) ]; then
        echo "webos-package: $f is over $max_file_mb MB" >&2
        fail=1
    fi
done < <(find "$work/data" -type f -print0)
if [ "$(stat -c %s "$ipk")" -gt $((max_ipk_mb * 1024 * 1024)) ]; then
    echo "webos-package: ipk is over $max_ipk_mb MB" >&2
    fail=1
fi
if command -v ares-package >/dev/null; then
    ares-package --info "$ipk" || fail=1
fi
[ "$fail" = 0 ] && echo "webos-package: ok"
exit "$fail"
