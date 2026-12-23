#!/usr/bin/env bash
# Builds the iOS app: Xcode compiles the Rust core (ios/build-rust.sh), the
# Metal shaders and the Swift shell. Neither kind of build needs a signing key.
#
#   ./build-ios.sh        the app for the simulator
#   ./build-ios.sh ipa    flag-guesser.ipa for iPhones, unsigned: whoever
#                         installs it signs it with their own Apple ID
#
# Needs: a Mac, rustup, and Xcode with its Metal toolchain.
#   rustup target add aarch64-apple-ios aarch64-apple-ios-sim
#   xcodebuild -downloadComponent MetalToolchain
#
# Environment (optional):
#   CONFIGURATION         Release (default) or Debug
set -euo pipefail
cd "$(dirname "$0")"

CONFIGURATION="${CONFIGURATION:-Release}"
OUT=target/ios
IPA=flag-guesser.ipa

case "${1:-simulator}" in
  simulator) sdk=iphonesimulator; platform='iOS Simulator'; signing=() ;;
  ipa) sdk=iphoneos; platform=iOS; signing=(CODE_SIGNING_ALLOWED=NO) ;;
  *) echo "usage: $0 [simulator|ipa]" >&2; exit 2 ;;
esac
APP="$OUT/Build/Products/$CONFIGURATION-$sdk/FlagGuesser.app"

[[ "$(uname -s)" == Darwin ]] || { echo "the iOS app can only be built on a Mac" >&2; exit 1; }
command -v xcodebuild >/dev/null || { echo "xcodebuild not found; install Xcode" >&2; exit 1; }
xcrun --sdk "$sdk" metal --version >/dev/null || exit 1

xcodebuild build -quiet \
  -project ios/FlagGuesser.xcodeproj \
  -scheme FlagGuesser \
  -configuration "$CONFIGURATION" \
  -destination "generic/platform=$platform" \
  -derivedDataPath "$OUT" \
  ${signing[@]+"${signing[@]}"}

if [[ "$sdk" == iphonesimulator ]]; then
  echo "Built $APP ($(du -sh "$APP" | cut -f1)). Install on a booted simulator with:"
  echo "  xcrun simctl install booted $APP && xcrun simctl launch booted gr.flagguesser"
  exit
fi

# An .ipa is a zip with the app in a folder called Payload.
rm -rf "$OUT/ipa" "$IPA" && mkdir -p "$OUT/ipa/Payload"
cp -R "$APP" "$OUT/ipa/Payload/"
(cd "$OUT/ipa" && zip -qrX "../../../$IPA" Payload)
echo "Built $IPA ($(du -h "$IPA" | cut -f1)), unsigned."
