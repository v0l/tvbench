#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

tag=${1:-}
[ -n "$tag" ] || { echo "usage: webos-release.sh <tag>  (for example v0.1.0)" >&2; exit 2; }
out=${WEBOS_RELEASE_OUT:-$repo/dist/webos}
app_id=${WEBOS_APP_ID:-io.v0l.tvbench}
arch=${WEBOS_RELEASE_ARCH:-armv7}
slug=${GITHUB_REPOSITORY:-v0l/tvbench}
pkg_dir=${WEBOS_PKG_OUT:-$repo/dist/webos}

workspace_version=$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p}' Cargo.toml | head -1)
version=${tag#v}
[ "$version" = "$workspace_version" ] || {
    echo "webos-release: tag $tag does not match workspace version $workspace_version" >&2
    exit 1
}

ipk_src=$pkg_dir/${app_id}_${version}_arm.ipk
[ -f "$ipk_src" ] || { echo "webos-release: $ipk_src not found, run scripts/webos-package.sh first" >&2; exit 1; }

app_path=usr/palm/applications/$app_id
control_version=$(ar p "$ipk_src" control.tar.gz | tar -xzO --wildcards '*control' | sed -n 's/^Version: //p')
appinfo_version=$(ar p "$ipk_src" data.tar.gz | tar -xzO "$app_path/appinfo.json" | jq -r .version)
[ "$control_version" = "$version" ] && [ "$appinfo_version" = "$version" ] || {
    echo "webos-release: ipk versions ($control_version, $appinfo_version) do not equal $version" >&2
    exit 1
}

name=tvbench-${tag}-webos-${arch}.ipk
icon=tvbench-webos-icon.png
manifest_name=$app_id.manifest.json
mkdir -p "$out"
cp "$ipk_src" "$out/$name"
ar p "$ipk_src" data.tar.gz | tar -xzO "$app_path/largeIcon.png" >"$out/$icon"
(cd "$out" && sha256sum "$name" >"$name.sha256")
hash=$(cut -d' ' -f1 "$out/$name.sha256")

base=https://github.com/$slug/releases/download/$tag
jq -n \
    --arg id "$app_id" \
    --arg version "$version" \
    --arg icon "$base/$icon" \
    --arg manifest "https://github.com/$slug/releases/latest/download/$manifest_name" \
    --arg ipk "$base/$name" \
    --arg hash "$hash" \
    --arg source "https://github.com/$slug" \
    '{
        id: $id,
        title: "tvbench",
        version: $version,
        type: "native",
        iconUri: $icon,
        manifestUri: $manifest,
        manifestUrl: $manifest,
        ipkUri: $ipk,
        ipkUrl: $ipk,
        ipkHash: {sha256: $hash},
        rootRequired: false,
        appDescription: "Ad free media centre for your own films, shows, live TV and radio",
        sourceUrl: $source
    }' >"$out/$manifest_name"

echo "ipk: $out/$name"
echo "sha256: $hash"
echo "manifest: $out/$manifest_name"
