#!/usr/bin/env bash
# Builds the iOS app for the simulator: Xcode compiles the Rust core
# (ios/build-rust.sh), the Metal shaders and the Swift shell. No signing needed.
#
# Needs: an Apple silicon Mac, rustup, and Xcode with its Metal toolchain.
#   rustup target add aarch64-apple-ios-sim
#   xcodebuild -downloadComponent MetalToolchain
#
# Environment (optional):
#   CONFIGURATION         Release (default) or Debug
set -euo pipefail
cd "$(dirname "$0")"

CONFIGURATION="${CONFIGURATION:-Release}"
OUT=target/ios
APP="$OUT/Build/Products/$CONFIGURATION-iphonesimulator/FlagGuesser.app"

[[ "$(uname -s)" == Darwin ]] || { echo "the iOS app can only be built on a Mac" >&2; exit 1; }
command -v xcodebuild >/dev/null || { echo "xcodebuild not found; install Xcode" >&2; exit 1; }
xcrun --sdk iphonesimulator metal --version >/dev/null || exit 1

xcodebuild build -quiet \
  -project ios/FlagGuesser.xcodeproj \
  -scheme FlagGuesser \
  -configuration "$CONFIGURATION" \
  -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath "$OUT"

echo "Built $APP ($(du -sh "$APP" | cut -f1)). Install on a booted simulator with:"
echo "  xcrun simctl install booted $APP && xcrun simctl launch booted gr.flagguesser"
