#!/usr/bin/env bash
# Builds the Rust core as a static library. Xcode runs this before it compiles
# the app (target "RustCore"), with its build settings in the environment.
set -euo pipefail
cd "$(dirname "$0")/.."

# Xcode starts scripts without the shell's PATH: add rustup's usual homes.
export PATH="$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin:/usr/local/opt/rustup/bin:$PATH"
command -v cargo >/dev/null || { echo "error: cargo not found; install Rust from https://rustup.rs" >&2; exit 1; }

case "$PLATFORM_NAME" in
  iphoneos) target=aarch64-apple-ios ;;
  iphonesimulator) target=aarch64-apple-ios-sim ;;
  *) echo "error: unsupported platform $PLATFORM_NAME" >&2; exit 1 ;;
esac

# The tests draw the screens in docs/; the shipped app leaves them out.
features=()
[[ "$CONFIGURATION" == Debug ]] && features=(--features scenes)

# Optimised in Debug too: rasterising flags is slow without it. SDKROOT is the
# iOS SDK here, which would break build.rs, as that runs on the Mac.
env -u SDKROOT cargo rustc --release --lib --crate-type staticlib --target "$target" ${features[@]+"${features[@]}"}

# Copy only a changed library, so Xcode links again only when it has to.
built="target/$target/release/libflagguesser.a"
mkdir -p "$BUILT_PRODUCTS_DIR"
cmp -s "$built" "$BUILT_PRODUCTS_DIR/libflagguesser.a" || cp "$built" "$BUILT_PRODUCTS_DIR/"
