#!/usr/bin/env bash
# Builds flag-guesser.apk: the Rust library for arm64 and 32-bit ARM, the
# resources with aapt2, then zipalign and apksigner. No Gradle, no Java code.
#
# Needs: rustup, the Android SDK (build-tools + a platform >= 35) and the NDK.
#   rustup target add aarch64-linux-android armv7-linux-androideabi
#
# Environment (all optional):
#   ANDROID_HOME          SDK location (default: ~/Library/Android/sdk or ~/Android/Sdk)
#   ANDROID_NDK_HOME      NDK location (default: newest under $ANDROID_HOME/ndk)
#   KEYSTORE, KEYSTORE_PASS, KEY_ALIAS
#                         release signing; without them a local debug key is used
set -euo pipefail
cd "$(dirname "$0")"

API=24
OUT=build
APK=flag-guesser.apk

sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
if [[ -z "$sdk" ]]; then
  for d in "$HOME/Library/Android/sdk" "$HOME/Android/Sdk"; do [[ -d "$d" ]] && sdk="$d" && break; done
fi
[[ -d "$sdk" ]] || { echo "Android SDK not found; set ANDROID_HOME" >&2; exit 1; }

newest() { ls -d "$@" 2>/dev/null | sort -V | tail -1; }
build_tools="$(newest "$sdk"/build-tools/*)"
platform="$(newest "$sdk"/platforms/android-*)"
ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:-$(newest "$sdk"/ndk/*)}}"
[[ -x "$build_tools/aapt2" ]] || { echo "build-tools not found in $sdk" >&2; exit 1; }
[[ -f "$platform/android.jar" ]] || { echo "no SDK platform in $sdk/platforms" >&2; exit 1; }
[[ -d "$ndk" ]] || { echo "NDK not found; set ANDROID_NDK_HOME" >&2; exit 1; }

case "$(uname -s)" in
  Darwin) host=darwin-x86_64 ;;   # the NDK ships universal binaries under this name
  Linux) host=linux-x86_64 ;;
  *) echo "unsupported host $(uname -s)" >&2; exit 1 ;;
esac
toolchain="$ndk/toolchains/llvm/prebuilt/$host/bin"

echo "SDK:   $sdk"
echo "NDK:   $ndk"
echo "Tools: $build_tools, $(basename "$platform")"

# 1. Native library -----------------------------------------------------------
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$toolchain/aarch64-linux-android$API-clang"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$toolchain/armv7a-linux-androideabi$API-clang"
cargo build --release --lib --target aarch64-linux-android --target armv7-linux-androideabi

rm -rf "$OUT" && mkdir -p "$OUT/apk/lib/arm64-v8a" "$OUT/apk/lib/armeabi-v7a"
cp target/aarch64-linux-android/release/libflagguesser.so "$OUT/apk/lib/arm64-v8a/"
cp target/armv7-linux-androideabi/release/libflagguesser.so "$OUT/apk/lib/armeabi-v7a/"

# 2. Resources and manifest -----------------------------------------------------
"$build_tools/aapt2" compile --dir android/res -o "$OUT/res.zip"
"$build_tools/aapt2" link \
  -o "$OUT/unaligned.apk" \
  -I "$platform/android.jar" \
  --manifest android/AndroidManifest.xml \
  --min-sdk-version $API --target-sdk-version 35 \
  "$OUT/res.zip"
(cd "$OUT/apk" && zip -qr ../unaligned.apk lib)

# 3. Align and sign ---------------------------------------------------------------
"$build_tools/zipalign" -f 4 "$OUT/unaligned.apk" "$OUT/aligned.apk"

if [[ -n "${KEYSTORE:-}" ]]; then
  ks="$KEYSTORE"; pass="${KEYSTORE_PASS:?set KEYSTORE_PASS}"; alias="${KEY_ALIAS:?set KEY_ALIAS}"
else
  ks="$HOME/.android/debug.keystore"; pass=android; alias=androiddebugkey
  if [[ ! -f "$ks" ]]; then
    mkdir -p "$(dirname "$ks")"
    keytool -genkeypair -keystore "$ks" -storepass android -keypass android -alias androiddebugkey \
      -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US" >/dev/null
  fi
  echo "Signing with the debug key (set KEYSTORE to sign a release)"
fi
"$build_tools/apksigner" sign --ks "$ks" --ks-pass "pass:$pass" --ks-key-alias "$alias" \
  --out "$APK" "$OUT/aligned.apk"
"$build_tools/apksigner" verify "$APK"

echo "Built $APK ($(du -h "$APK" | cut -f1)). Install with: adb install -r $APK"
