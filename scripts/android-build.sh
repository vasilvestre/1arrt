#!/usr/bin/env bash
# Build a debug-signed onerarrt Android APK without Gradle, the same way rune's own
# scripts/android-run.sh does for its examples. Needs Android SDK platform + build-tools
# (aapt2, d8, zipalign, apksigner), the NDK, and kotlinc on PATH.
#
#   scripts/android-build.sh                 # arm64-v8a, release, into dist/
#   scripts/android-build.sh --abi x86_64    # emulator ABI
#   scripts/android-build.sh --install       # also adb install + launch
#
# Rune's Kotlin host (dev.rune.RuneActivity etc.) is not vendored: this script compiles it
# straight from the "rune" crate's own checkout, found via `cargo metadata`, so it always
# matches the rev pinned in Cargo.toml.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$(pwd)"

PKG=onerarrt-ui
LIB_STEM=onerarrt_ui
MANIFEST="$ROOT/ui/android/AndroidManifest.xml"
PROFILE=release
CARGO_PROFILE_ARGS=(--release)
ABI="arm64-v8a"
INSTALL=0
OUT_DIR="$ROOT/dist"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --debug) PROFILE="debug"; CARGO_PROFILE_ARGS=() ;;
    --abi) shift; ABI="$1" ;;
    --install) INSTALL=1 ;;
    --out) shift; OUT_DIR="$1" ;;
    --help|-h) sed -n '2,10p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done

case "$ABI" in
  arm64-v8a) TARGET="aarch64-linux-android" ;;
  x86_64) TARGET="x86_64-linux-android" ;;
  *) echo "unsupported ABI: $ABI (expected arm64-v8a or x86_64)" >&2; exit 2 ;;
esac

SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
[ -n "$SDK" ] && [ -d "$SDK" ] || { echo "ANDROID_HOME (or ANDROID_SDK_ROOT) is not set" >&2; exit 1; }

NDK="${ANDROID_NDK_LATEST_HOME:-${ANDROID_NDK_HOME:-}}"
if { [ -z "$NDK" ] || [ ! -d "$NDK" ]; } && [ -d "$SDK/ndk" ]; then
  NDK="$(ls -1d "$SDK"/ndk/* 2>/dev/null | sort -V | tail -n 1)"
fi
[ -n "$NDK" ] && [ -d "$NDK" ] || { echo "Android NDK not found (set ANDROID_NDK_LATEST_HOME or ANDROID_NDK_HOME)" >&2; exit 1; }

PLATFORM_DIR="$(ls -1d "$SDK"/platforms/android-* 2>/dev/null | sort -V | tail -n 1)"
BUILD_TOOLS="$(ls -1d "$SDK"/build-tools/* 2>/dev/null | sort -V | tail -n 1)"
ANDROID_JAR="$PLATFORM_DIR/android.jar"
if [ ! -f "$ANDROID_JAR" ] || [ ! -x "$BUILD_TOOLS/aapt2" ] || [ ! -x "$BUILD_TOOLS/d8" ]; then
  echo "Android SDK platform or build-tools (aapt2, d8) missing under $SDK" >&2
  exit 1
fi

HOST_OS="$(uname -s)"
case "$HOST_OS" in
  Linux) PREBUILT="linux-x86_64" ;;
  Darwin) PREBUILT="darwin-x86_64" ;;
  *) echo "unsupported host OS for scripts/android-build.sh: $HOST_OS" >&2; exit 1 ;;
esac

NDK_BIN="$NDK/toolchains/llvm/prebuilt/$PREBUILT/bin"
CC_PATH="$(ls -1 "$NDK_BIN/$TARGET"*-clang 2>/dev/null | sort -V | tail -n 1)"
AR_PATH="$NDK_BIN/llvm-ar"
[ -n "$CC_PATH" ] && [ -x "$CC_PATH" ] || { echo "Android NDK clang not found for $TARGET in $NDK_BIN" >&2; exit 1; }

TARGET_ENV="${TARGET//-/_}"
TARGET_UPPER="$(printf '%s' "$TARGET_ENV" | tr '[:lower:]' '[:upper:]')"
export "CC_${TARGET_ENV}=$CC_PATH"
export "AR_${TARGET_ENV}=$AR_PATH"
export "CARGO_TARGET_${TARGET_UPPER}_LINKER=$CC_PATH"

echo "Locating rune's Kotlin host..."
RUNE_MANIFEST="$(cargo metadata --format-version 1 --locked | python3 -c '
import json, sys
data = json.load(sys.stdin)
for p in data["packages"]:
    if p["name"] == "rune":
        print(p["manifest_path"])
        break
')"
[ -n "$RUNE_MANIFEST" ] || { echo "could not find the rune crate in cargo metadata" >&2; exit 1; }
KOTLIN_SRC="$(dirname "$RUNE_MANIFEST")/android/src/main/java/dev/rune"
[ -d "$KOTLIN_SRC" ] || { echo "no Kotlin host at $KOTLIN_SRC (rune checkout out of date?)" >&2; exit 1; }

echo "Building $PKG ($TARGET, $PROFILE)..."
cargo build --locked -p "$PKG" --lib --target "$TARGET" "${CARGO_PROFILE_ARGS[@]}"

SO_PATH="$ROOT/target/$TARGET/$PROFILE/lib${LIB_STEM}.so"
[ -f "$SO_PATH" ] || { echo "expected shared library not found: $SO_PATH" >&2; exit 1; }

OUT="$ROOT/target/android/$PKG/$ABI"
rm -rf "$OUT"
mkdir -p "$OUT/apk/lib/$ABI" "$OUT/dex"

echo "Compiling Kotlin host (dev.rune)..."
kotlinc -cp "$ANDROID_JAR" -jvm-target 11 -d "$OUT/classes.jar" "$KOTLIN_SRC"/*.kt

KOTLIN_STDLIB=""
KOTLIN_HOME="$(cd "$(dirname "$(command -v kotlinc)")/.." && pwd)"
for candidate in "$KOTLIN_HOME/lib/kotlin-stdlib.jar" "$KOTLIN_HOME/libexec/lib/kotlin-stdlib.jar"; do
  [ -f "$candidate" ] && KOTLIN_STDLIB="$candidate" && break
done

D8_INPUTS=("$OUT/classes.jar")
[ -n "$KOTLIN_STDLIB" ] && D8_INPUTS+=("$KOTLIN_STDLIB")
"$BUILD_TOOLS/d8" --lib "$ANDROID_JAR" --min-api 26 --output "$OUT/dex" "${D8_INPUTS[@]}"

echo "Packaging APK..."
"$BUILD_TOOLS/aapt2" link -I "$ANDROID_JAR" --manifest "$MANIFEST" -o "$OUT/unaligned.apk"
cp "$OUT/dex/classes.dex" "$OUT/apk/classes.dex"
cp "$SO_PATH" "$OUT/apk/lib/$ABI/lib${LIB_STEM}.so"
(cd "$OUT/apk" && zip -q -r "$OUT/unaligned.apk" classes.dex "lib/$ABI/lib${LIB_STEM}.so")

"$BUILD_TOOLS/zipalign" -f -p 4 "$OUT/unaligned.apk" "$OUT/aligned.apk"

# Debug-signed only: good enough to side-load, not what a Play Store release needs.
KEYSTORE="$OUT/debug.keystore"
keytool -genkeypair -noprompt -keystore "$KEYSTORE" -storepass android -keypass android \
    -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=onerarrt Debug,O=onerarrt,C=US" >/dev/null 2>&1

mkdir -p "$OUT_DIR"
APK="$OUT_DIR/${PKG}-${ABI}.apk"
"$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-pass pass:android --key-pass pass:android \
    --out "$APK" "$OUT/aligned.apk"

echo "Built APK: $APK"
[ "$INSTALL" -eq 1 ] || exit 0

APP_ID="$(awk -F'"' '/package=/{print $2; exit}' "$MANIFEST")"
echo "Installing and launching $APP_ID..."
adb install -r "$APK"
adb shell am start -n "$APP_ID/dev.rune.RuneActivity"
