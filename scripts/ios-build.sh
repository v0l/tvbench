#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

mode=${1:-sim}
profile=${IOS_PROFILE:-release}
bundle_id=${IOS_BUNDLE_ID:-net.benchsuite.tvbench}
out=${IOS_OUT:-$repo/target/ios}

case "$mode" in
sim)
    target=aarch64-apple-ios-sim
    platform=iPhoneSimulator
    ;;
device)
    target=aarch64-apple-ios
    platform=iPhoneOS
    ;;
compile)
    target=aarch64-apple-ios
    platform=iPhoneOS
    ;;
*)
    echo "usage: ios-build.sh sim|device|compile" >&2
    exit 2
    ;;
esac

[ "$(uname -s)" = Darwin ] || { echo "ios-build: needs macOS with Xcode" >&2; exit 1; }
command -v xcrun >/dev/null || { echo "ios-build: xcrun not found, install Xcode" >&2; exit 1; }
IPHONEOS_DEPLOYMENT_TARGET=$(plutil -extract MinimumOSVersion raw ios/Info.plist)
export IPHONEOS_DEPLOYMENT_TARGET
rustup target add "$target" >/dev/null 2>&1 || true

start=$(date +%s)
cargo build -p tv-app --bin tvbench --profile "$profile" --target "$target" \
    --no-default-features --features ios
built=$(date +%s)

bin=target/$target/$profile/tvbench
echo "binary: $(du -h "$bin" | cut -f1) $bin"
echo "build seconds: $((built - start))"

[ "$mode" = compile ] && exit 0

app=$out/tvbench-$mode.app
rm -rf "$app"
mkdir -p "$app"
cp "$bin" "$app/tvbench"
sed -e "s/__PLATFORM__/$platform/" -e "s/net.benchsuite.tvbench/$bundle_id/" ios/Info.plist > "$app/Info.plist"
plutil -lint "$app/Info.plist" >/dev/null

if [ "$mode" = sim ]; then
    codesign --force --sign - "$app"
else
    identity=${IOS_SIGN_IDENTITY:-}
    prov=${IOS_PROVISION:-}
    if [ -z "$identity" ] || [ -z "$prov" ] || [ ! -f "$prov" ]; then
        echo "ios-build: a device build needs IOS_SIGN_IDENTITY (an Apple Development identity)" >&2
        echo "ios-build: and IOS_PROVISION (a development .mobileprovision that lists the iPad UDID)" >&2
        echo "ios-build: see docs/ios.md for how to create them" >&2
        exit 1
    fi
    cp "$prov" "$app/embedded.mobileprovision"
    security cms -D -i "$prov" > "$out/profile.plist"
    plutil -extract Entitlements xml1 -o "$out/entitlements.plist" "$out/profile.plist"
    codesign --force --sign "$identity" --entitlements "$out/entitlements.plist" "$app"
fi

echo "app: $app ($(du -sh "$app" | cut -f1))"
