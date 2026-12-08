#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
debs=${TVBENCH_DEB_DIR:-$repo/out/deb}
out=${TVBENCH_REPO_OUT:-$repo/out/apt}
suite=${TVBENCH_REPO_SUITE:-stable}
component=main

die() { echo "build-repo: $*" >&2; exit 1; }

[ -n "${TVBENCH_REPO_KEY_DIR:-}" ] || die "set TVBENCH_REPO_KEY_DIR to a directory outside the repository that holds the signing key"
[ -n "${TVBENCH_REPO_KEY_ID:-}" ] || die "set TVBENCH_REPO_KEY_ID to the signing key id in that directory"
[ -d "$TVBENCH_REPO_KEY_DIR" ] || die "$TVBENCH_REPO_KEY_DIR does not exist"
case "$(realpath "$TVBENCH_REPO_KEY_DIR")" in
    "$repo" | "$repo"/*) die "the signing key directory must be outside the repository" ;;
esac
command -v reprepro > /dev/null || die "missing reprepro (apt install reprepro)"
command -v gpg > /dev/null || die "missing gpg"
ls "$debs"/*.deb > /dev/null 2>&1 || die "no .deb files in $debs"

rm -rf "$out"
mkdir -p "$out/conf"
cat > "$out/conf/distributions" <<EOF
Origin: tvbench
Label: tvbench
Codename: $suite
Suite: $suite
Architectures: arm64
Components: $component
Description: tvbench packages
SignWith: $TVBENCH_REPO_KEY_ID
EOF

export GNUPGHOME=$TVBENCH_REPO_KEY_DIR
for deb in "$debs"/*.deb; do
    reprepro -b "$out" includedeb "$suite" "$deb"
done

rm -rf "$out/conf" "$out/db"
gpg --export "$TVBENCH_REPO_KEY_ID" > "$out/tvbench-archive-keyring.pgp"
echo "repository: $out (serve this directory as a static site)"
