#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
SDK=${ANDROID_HOME:-$HOME/Android/Sdk}
export ANDROID_HOME=$SDK
export ANDROID_NDK_ROOT=${ANDROID_NDK_ROOT:-$(ls -d "$SDK"/ndk/* | sort -V | tail -1)}
export ANDROID_NDK_HOME=$ANDROID_NDK_ROOT
BT=$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)
ANDROID_LINT_JAVA=21
if [ -z "${JAVA_HOME:-}" ]; then
    JAVA_HOME=$(ls -d /usr/lib/jvm/java-"$ANDROID_LINT_JAVA"-openjdk-* 2>/dev/null | head -1)
    [ -n "$JAVA_HOME" ] || { echo "android-build: Java $ANDROID_LINT_JAVA is needed (the Android lint tool rejects newer ones), set JAVA_HOME" >&2; exit 1; }
    export JAVA_HOME
fi
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
OUT=$ROOT/dist/android
GRADLE_DIR=$ROOT/packaging/android
if [ "${1:-}" = "--help" ]; then
    cat <<'HELP'
usage: scripts/android-build.sh

Builds the Android and Android TV APK: cargo-ndk for the Rust library, Gradle
for the activity and lumina's ExoPlayer bridge, then zipalign and apksigner.
Output: dist/android/tvbench-<version>-android-<abi>.apk

  ABI=arm64-v8a   device ABI (default), armeabi-v7a for 32 bit boxes such as
                  Chromecast with Google TV, x86_64 for the emulator, or
                  universal for one APK with arm64-v8a and armeabi-v7a
  REQUIRE_RELEASE_KEY=1   fail instead of signing with the debug key
  RELEASE=1       release build, not debuggable
  KEYSTORE KEYSTORE_PASS KEY_PASS KEY_ALIAS   sign with this key, the debug key otherwise
HELP
    exit 0
fi
if [ -n "${RELEASE:-}" ]; then FLAG=--release; TASK=assembleRelease; VARIANT=release; else FLAG=; TASK=assembleDebug; VARIANT=debug; fi
ABI=${ABI:-arm64-v8a}
case "$ABI" in
    universal) ABIS="arm64-v8a armeabi-v7a" ;;
    arm64-v8a|armeabi-v7a|x86_64) ABIS=$ABI ;;
    *) echo "ABI must be arm64-v8a, armeabi-v7a, x86_64 or universal, not $ABI" >&2; exit 1 ;;
esac
triples_of() {
    case "$1" in
        arm64-v8a) echo "aarch64-linux-android aarch64-linux-android" ;;
        armeabi-v7a) echo "arm-linux-androideabi armv7a-linux-androideabi" ;;
        x86_64) echo "x86_64-linux-android x86_64-linux-android" ;;
    esac
}
if [ -n "${REQUIRE_RELEASE_KEY:-}" ] && [ ! -s "${KEYSTORE:-/nonexistent}" ]; then
    echo "android-build: REQUIRE_RELEASE_KEY is set and KEYSTORE names no keystore, refusing the debug key" >&2
    exit 1
fi

JNI=$TARGET/android-jni
rm -rf "$JNI"
LLVM=$ANDROID_NDK_ROOT/toolchains/llvm/prebuilt/linux-x86_64
SYSROOT=$LLVM/sysroot
CLANG_INCLUDE=$(ls -d "$LLVM"/lib/clang/*/include | sort -V | tail -1)
export LIBCLANG_PATH=${LIBCLANG_PATH:-$(ls -d /usr/lib/llvm-*/lib | sort -V | tail -1)}
OPUS_CMAKE_MINIMUM=3.5
export CMAKE_POLICY_VERSION_MINIMUM=${CMAKE_POLICY_VERSION_MINIMUM:-$OPUS_CMAKE_MINIMUM}
JNILIBS=$GRADLE_DIR/app/src/main/jniLibs
rm -rf "$JNILIBS"
for abi in $ABIS; do
    read -r TRIPLE CLANG_TRIPLE <<<"$(triples_of "$abi")"
    export BINDGEN_EXTRA_CLANG_ARGS="--target=${CLANG_TRIPLE}26 -isysroot $SYSROOT -I$SYSROOT/usr/include -I$SYSROOT/usr/include/$TRIPLE -I$CLANG_INCLUDE"
    cargo ndk --platform 26 -t "$abi" -o "$JNI" build --lib -p tv-android $FLAG
    LIB=$JNI/$abi/libtvbench.so
    [ -f "$LIB" ] || { echo "cargo ndk did not produce $LIB" >&2; exit 1; }
    mkdir -p "$JNILIBS/$abi"
    cp "$LIB" "$JNILIBS/$abi/libtvbench.so"
    [ -z "${RELEASE:-}" ] || "$LLVM/bin/llvm-strip" --strip-all "$JNILIBS/$abi/libtvbench.so"
done

LUMINA_REV=$(sed -n 's/.*lumina-video.git", rev = "\([0-9a-f]*\)".*/\1/p' crates/tv-android/Cargo.toml | head -1)
LUMINA_DIR=$(ls -d "$HOME"/.cargo/git/checkouts/lumina-video-*/"${LUMINA_REV:0:7}" | head -1)
[ -d "$LUMINA_DIR/android/lumina-video-bridge" ] || { echo "no lumina checkout for $LUMINA_REV" >&2; exit 1; }
export LUMINA_BRIDGE_DIR=$LUMINA_DIR/android/lumina-video-bridge
GLASS_REV=$(sed -n 's/^glass_bench = .*glass_bench", rev = "\([0-9a-f]*\)".*/\1/p' Cargo.toml | head -1)
GLASS_DIR=$(ls -d "$HOME"/.cargo/git/checkouts/glass_bench-*/"${GLASS_REV:0:7}" 2>/dev/null | head -1)
[ -d "$GLASS_DIR/crates/glass_bench/android" ] || { echo "no glass_bench checkout for $GLASS_REV" >&2; exit 1; }
export GLASS_BENCH_ANDROID_DIR=$GLASS_DIR/crates/glass_bench/android
printf 'sdk.dir=%s\n' "$SDK" > "$GRADLE_DIR/local.properties"

VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p}' Cargo.toml | head -1)
export VERSION_NAME=$VERSION
if [ -n "${KEYSTORE:-}" ]; then
    export KEYSTORE_FILE=$KEYSTORE KEYSTORE_PASSWORD=${KEYSTORE_PASS:?} KEY_PASSWORD=${KEY_PASS:-$KEYSTORE_PASS}
    export KEY_ALIAS=${KEY_ALIAS:-}
fi
(cd "$GRADLE_DIR" && ./gradlew --no-daemon ":app:$TASK")

mkdir -p "$OUT"
NAME=tvbench-$VERSION-android-$ABI
[ -n "${RELEASE:-}" ] || NAME=$NAME-debug
APK=$OUT/$NAME.apk
BUILT=$(ls "$GRADLE_DIR"/app/build/outputs/apk/"$VARIANT"/*.apk | head -1)
"$BT/zipalign" -f -p 4 "$BUILT" "$OUT/aligned.apk"
if [ -n "${KEYSTORE:-}" ]; then
    "$BT/apksigner" sign --ks "$KEYSTORE" --ks-pass "pass:${KEYSTORE_PASS:?}" \
        --key-pass "pass:${KEY_PASS:-$KEYSTORE_PASS}" \
        ${KEY_ALIAS:+--ks-key-alias "$KEY_ALIAS"} --out "$APK" "$OUT/aligned.apk"
else
    "$BT/apksigner" sign --ks "$HOME/.android/debug.keystore" --ks-pass pass:android \
        --key-pass pass:android --out "$APK" "$OUT/aligned.apk"
fi
rm -f "$APK.idsig" "$OUT/aligned.apk"

LISTING=$(unzip -l "$APK")
for abi in $ABIS; do
    grep -q "lib/$abi/libtvbench.so" <<<"$LISTING" || { echo "APK has no native library for $abi" >&2; exit 1; }
done
[ "$(grep -c 'lib/.*/libtvbench.so' <<<"$LISTING")" = "$(wc -w <<<"$ABIS")" ] || { echo "APK carries a native library for an ABI that was not asked for" >&2; exit 1; }
grep -q "classes.*dex" <<<"$LISTING" || { echo "APK has no code, the activity and the ExoPlayer bridge are missing" >&2; exit 1; }
BRIDGED=$("$BT/dexdump" "$APK" 2>/dev/null | grep -c "Lorg/glassbench/text/TextBridge;" || true)
[ "$BRIDGED" -gt 0 ] || { echo "APK has no org.glassbench.text.TextBridge, the soft keyboard sends no text" >&2; exit 1; }
BADGING=$("$BT/aapt2" dump badging "$APK")
grep -q "application-icon-[0-9]*:'res/" <<<"$BADGING" || { echo "APK has no launcher icon" >&2; exit 1; }
grep -q "leanback-launchable-activity" <<<"$BADGING" || { echo "APK is not launchable on Android TV" >&2; exit 1; }
if [ -n "${RELEASE:-}" ]; then
    ! grep -q 'application-debuggable' <<<"$BADGING" || { echo "release APK is debuggable" >&2; exit 1; }
fi
(cd "$OUT" && sha256sum "$NAME.apk" > "$NAME.apk.sha256")
echo "built $APK ($(stat -c %s "$APK") bytes)"
