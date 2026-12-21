#!/bin/bash
set -uo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d /tmp/tvbench-webos-test.XXXXXX)
trap 'rm -rf "$work"' EXIT
fail=0
check() {
    local name=$1
    shift
    if "$@" >"$work/last.log" 2>&1; then
        echo "ok   $name"
    else
        echo "FAIL $name"
        sed 's/^/     /' "$work/last.log" | tail -8
        fail=1
    fi
}

bin=${WEBOS_BIN:-}
if [ -z "$bin" ]; then
    bin=$work/tvbench
    printf '.globl _start\n_start:\n\tnop\n' |
        arm-linux-gnueabi-gcc -nostdlib -x assembler - -o "$bin" || { echo "no arm toolchain for the fixture binary" >&2; exit 1; }
fi

version=$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p}' "$repo/Cargo.toml" | head -1)
out=$work/out
ff=${WEBOS_FFMPEG:-}
licence_script=${WEBOS_LICENCE_SCRIPT:-}
if [ -z "$ff" ]; then
    ff=$work/ffmpeg
    mkdir -p "$ff/lib"
    for l in libavcodec.so.61.19.101 libavformat.so.61.7.100 libavutil.so.59.39.100 libswresample.so.5.3.100 libswscale.so.8.3.100; do
        cp "$bin" "$ff/lib/$l"
        ln -s "$l" "$ff/lib/${l%.*.*}"
        ln -s "$l" "$ff/lib/${l%.so.*}.so"
    done
    echo 'GNU LESSER GENERAL PUBLIC LICENSE Version 2.1' >"$ff/COPYING.LGPLv2.1"
    licence_script=$work/notice.sh
    printf '#!/bin/bash\necho "FFmpeg notice for $1"\n' >"$licence_script"
fi
WEBOS_BIN=$bin WEBOS_PKG_OUT=$out WEBOS_FFMPEG=$ff WEBOS_LICENCE_SCRIPT=$licence_script \
    "$repo/scripts/webos-package.sh" >"$work/package.log" 2>&1 || { cat "$work/package.log"; exit 1; }
ipk=$out/io.v0l.tvbench_${version}_arm.ipk
x=$work/x
mkdir -p "$x/data" "$x/control"
ar p "$ipk" data.tar.gz | tar -xz -C "$x/data"
ar p "$ipk" control.tar.gz | tar -xz -C "$x/control"
app=$x/data/usr/palm/applications/io.v0l.tvbench
info=$app/appinfo.json

members() { [ "$(ar t "$ipk" | tr '\n' ' ')" = "debian-binary control.tar.gz data.tar.gz " ] && [ "$(ar p "$ipk" debian-binary)" = 2.0 ]; }

required_fields() {
    for f in id version vendor type main title icon largeIcon splashBackground; do
        jq -e --arg f "$f" '.[$f] | strings | length > 0' "$info" >/dev/null || { echo "missing $f"; return 1; }
    done
}

id_and_type() {
    [ "$(jq -r .id "$info")" = io.v0l.tvbench ] && [ "$(jq -r .type "$info")" = native ] &&
        jq -r .id "$info" | grep -qE '^[a-z0-9]+(\.[a-z0-9-]+)+$'
}

semver_version() { jq -r .version "$info" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+$'; }

version_matches_workspace() {
    [ "$(jq -r .version "$info")" = "$version" ] && grep -q "^Version: $version\$" "$x/control/control"
}

manifest_files_exist() {
    for f in main icon largeIcon splashBackground; do
        [ -f "$app/$(jq -r --arg f "$f" '.[$f]' "$info")" ] || { echo "missing file for $f"; return 1; }
    done
}

main_is_arm_executable() {
    local main=$app/$(jq -r .main "$info")
    [ -x "$main" ] || return 1
    local h
    h=$(readelf -h "$main")
    grep -q 'Class: *ELF32' <<<"$h" && grep -q 'Machine: *ARM' <<<"$h"
}

png_size() { python3 -c 'import struct,sys;d=open(sys.argv[1],"rb").read();print("%dx%d"%struct.unpack(">II",d[16:24]))' "$1"; }

image_sizes() {
    [ "$(png_size "$app/$(jq -r .icon "$info")")" = 80x80 ] &&
        [ "$(png_size "$app/$(jq -r .largeIcon "$info")")" = 130x130 ] &&
        [ "$(png_size "$app/$(jq -r .splashBackground "$info")")" = 1920x1080 ]
}

no_big_files() { [ -z "$(find "$x" -type f -size +48M)" ]; }

no_secrets() {
    ! grep -rIlE 'BEGIN [A-Z ]*PRIVATE KEY|nsec1[a-z0-9]{20}|api[_-]?key *[:=]|password *[:=]' "$x"
}

only_app_dir() { [ "$(cd "$x/data" && find . -type f | grep -vcE '^./usr/palm/(applications/io.v0l.tvbench/|packages/io.v0l.tvbench/packageinfo.json$)')" = 0 ]; }
official_packager_fields() {
    grep -q '^webOS-Package-Format-Version: ' "$x/control/control" && grep -q '^webOS-Packager-Version: ' "$x/control/control" &&
        [ "$(jq -r .app "$x/data/usr/palm/packages/io.v0l.tvbench/packageinfo.json")" = io.v0l.tvbench ]
}
files_are_dated() { [ "$(find "$app" -type f ! -newermt 1980-01-01 | wc -l)" = 0 ]; }

ffmpeg_libs_by_soname() {
    local want
    want=$(cd "$ff/lib" && ls lib*.so.* | grep -vE '\.so\.[0-9]+\.[0-9]+' | sort)
    [ -n "$want" ] && [ "$(cd "$app/lib" && ls | sort)" = "$want" ] && [ -z "$(find "$app/lib" -type l)" ]
}

ffmpeg_libs_cover_main() {
    local need
    need=$(readelf -d "$app/tvbench" | sed -n 's/.*NEEDED.*\[\(lib\(av\|sw\)[a-z]*\.so\.[0-9]*\)\]/\1/p')
    for l in $need; do [ -f "$app/lib/$l" ] || { echo "missing $l"; return 1; }; done
}

lgpl_text_and_notice() { grep -q 'LESSER GENERAL PUBLIC LICENSE' "$app/COPYING.LGPLv2.1" && grep -q FFmpeg "$app/THIRD_PARTY_LICENSES"; }

check "ipk members" members
check "appinfo required fields" required_fields
check "appinfo id and type" id_and_type
check "appinfo version is semver" semver_version
check "version equals workspace version" version_matches_workspace
check "every file the manifest names exists" manifest_files_exist
check "main is an executable 32 bit ARM ELF" main_is_arm_executable
check "icon sizes" image_sizes
check "no file over 48 MB" no_big_files
check "no secrets" no_secrets
check "only the app dir is written" only_app_dir
check "package info and the official packager fields" official_packager_fields
check "no file is dated 1970" files_are_dated
check "FFmpeg libraries ship once each under their soname" ffmpeg_libs_by_soname
check "every FFmpeg library the main binary needs is in lib" ffmpeg_libs_cover_main
check "LGPL text and FFmpeg notice ship" lgpl_text_and_notice
check "package refuses an x86 binary" bash -c "! WEBOS_BIN=/bin/true WEBOS_PKG_OUT=$work/bad '$repo/scripts/webos-package.sh'"

for s in install remove; do
    check "$s refuses without an address" bash -c "! '$repo/scripts/webos-$s.sh' --dry-run"
    check "$s dry run prints the plan" bash -c "'$repo/scripts/webos-$s.sh' 192.0.2.1 --dry-run --ipk '$ipk' | grep -q 'dry run: nothing was touched'"
    check "$s dry run over ssh" bash -c "'$repo/scripts/webos-$s.sh' 192.0.2.1 --route ssh --dry-run --ipk '$ipk' | grep -q 'dry run'"
done
check "install dry run lists the app check" bash -c "'$repo/scripts/webos-install.sh' 192.0.2.1 --dry-run --ipk '$ipk' | grep -q 'applicationManager/listApps'"
check "remove touches only app id and data dir" bash -c "'$repo/scripts/webos-remove.sh' 192.0.2.1 --dry-run | grep -E 'rm |remove' | grep -vE 'io.v0l.tvbench|/media/developer/tvbench' | grep -q . && exit 1 || exit 0"
check "remove refuses a system data dir" bash -c "! WEBOS_DATA_DIR=/var '$repo/scripts/webos-remove.sh' 192.0.2.1 --dry-run"
check "remove refuses the developer apps dir" bash -c "! WEBOS_DATA_DIR=/media/developer/apps '$repo/scripts/webos-remove.sh' 192.0.2.1 --dry-run"
check "remove refuses the developer root" bash -c "! WEBOS_DATA_DIR=/media/developer '$repo/scripts/webos-remove.sh' 192.0.2.1 --dry-run"
check "remove refuses a dotdot path" bash -c "! WEBOS_DATA_DIR=/media/developer/tvbench/../apps '$repo/scripts/webos-remove.sh' 192.0.2.1 --dry-run"
check "remove accepts a dir holding the app id" bash -c "WEBOS_DATA_DIR=/media/developer/io.v0l.tvbench '$repo/scripts/webos-remove.sh' 192.0.2.1 --dry-run"

mkdir -p "$work/noip"
printf '#!/bin/bash\nexit 0\n' >"$work/noip/ip"
chmod +x "$work/noip/ip"
check "real install fails without a serve address" bash -c "out=\$(PATH=$work/noip:\$PATH '$repo/scripts/webos-install.sh' 192.0.2.1 --ipk '$ipk' 2>&1); [ \$? != 0 ] && grep -q WEBOS_SERVE_HOST <<<\"\$out\" && ! grep -q 'tv#' <<<\"\$out\""
check "dry run keeps the placeholder address" bash -c "PATH=$work/noip:\$PATH '$repo/scripts/webos-install.sh' 192.0.2.1 --dry-run --ipk '$ipk' | grep -q DESKTOP_ADDRESS"

release_out=$work/release
release_run() { WEBOS_PKG_OUT=$out WEBOS_RELEASE_OUT=$release_out "$repo/scripts/webos-release.sh" "$@"; }
release_files() {
    release_run "v$version" &&
        [ -f "$release_out/tvbench-v$version-webos-armv7.ipk" ] &&
        (cd "$release_out" && sha256sum -c "tvbench-v$version-webos-armv7.ipk.sha256")
}
manifest_fields() {
    local m=$release_out/io.v0l.tvbench.manifest.json hash
    hash=$(sha256sum "$release_out/tvbench-v$version-webos-armv7.ipk" | cut -d' ' -f1)
    jq -e --arg v "$version" --arg h "$hash" '.id == "io.v0l.tvbench" and .version == $v and .type == "native" and .rootRequired == false and .ipkHash.sha256 == $h and (.ipkUri | endswith("tvbench-v" + $v + "-webos-armv7.ipk")) and (.iconUri | length > 0) and (.manifestUri | endswith("io.v0l.tvbench.manifest.json")) and (.title | length > 0)' "$m"
}
check "release names, hashes the ipk" release_files
check "manifest fields and ipk hash" manifest_fields
check "release refuses a tag that is not the workspace version" bash -c "! WEBOS_PKG_OUT=$out WEBOS_RELEASE_OUT=$work/r2 '$repo/scripts/webos-release.sh' v99.0.0"

exit $fail
