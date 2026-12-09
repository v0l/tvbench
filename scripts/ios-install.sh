#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
export PATH=$HOME/.cargo/bin:$PATH

device=${IOS_DEVICE:-FED18265-DF1A-5AD2-976D-7234D83D408F}
bundle_id=${IOS_BUNDLE_ID:-net.benchsuite.tvbench}
keychain=$HOME/Library/Keychains/login.keychain-db
profile=${IOS_PROVISION:-$(ls "$HOME"/Library/Developer/Xcode/UserData/Provisioning\ Profiles/*.mobileprovision | head -1)}
identity=${IOS_SIGN_IDENTITY:-$(security find-identity -v -p codesigning | sed -n 's/.*"\(Apple Development: [^"]*\)".*/\1/p' | head -1)}

[ -n "$identity" ] || { echo "ios-install: no Apple Development identity in the keychain" >&2; exit 1; }

read -r -s -p "Mac login password: " pw
echo
security unlock-keychain -p "$pw" "$keychain"
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$pw" "$keychain" >/dev/null

IOS_SIGN_IDENTITY=$identity IOS_PROVISION=$profile scripts/ios-build.sh device
xcrun devicectl device install app --device "$device" target/ios/tvbench-device.app
xcrun devicectl device process launch --device "$device" --console "$bundle_id"
