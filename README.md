# Flag Guesser

A flag quiz for Android and iOS, written in Rust. The game, the UI and the assets are one shared core that rasterises everything with [tiny-skia](https://github.com/linebender/tiny-skia). On Android it runs on `NativeActivity` and OpenGL ES 3, with no Java or Kotlin. On iOS a small Swift app draws it with Metal. All 195 flags, two weights of Manrope and the UI icons fit in a 790 KB asset pack, and the whole APK is about 2.2 MB.

<p align="center">
  <img src="docs/home.png" width="24%" alt="Home screen">
  <img src="docs/choice-answered.png" width="24%" alt="Multiple choice after an answer">
  <img src="docs/typing.png" width="24%" alt="Typing an answer in dark mode">
  <img src="docs/results.png" width="24%" alt="Results with missed flags">
</p>

## Download

| Phone | File | Needs |
| --- | --- | --- |
| Android | [flag-guesser.apk](https://github.com/VinceRanches/flag-guesser/releases/latest/download/flag-guesser.apk) | Android 7.0 or later |
| iPhone | [flag-guesser.ipa](https://github.com/VinceRanches/flag-guesser/releases/latest/download/flag-guesser.ipa) | iOS 17 or later, and a computer to install it |

Older versions are on the [Releases page](https://github.com/VinceRanches/flag-guesser/releases).

**Android:** open the file on your phone. Android asks you to allow installs from your browser the first time.

**iPhone:** the app isn't on the App Store, and iPhones only run apps that are signed. The file is unsigned, so you sign it with your own Apple ID, which a sideloading tool such as AltStore Classic does for you:

1. Install AltStore on your iPhone from a [Mac](https://faq.altstore.io/altstore-classic/how-to-install-altstore-macos) or a [Windows PC](https://faq.altstore.io/altstore-classic/how-to-install-altstore-windows).
2. Download `flag-guesser.ipa` on your iPhone.
3. In AltStore, open *My Apps*, tap **+** and choose the file.

With a free Apple ID, Apple makes sideloaded apps expire after 7 days. AltStore renews them in the background while your computer runs AltServer on the same Wi-Fi.

## Features

- **195 flags**: every UN member and observer state, with alternative names also accepted ("Holland", "UK", "Burma", "Cote d'Ivoire", and so on).
- **Two ways to answer.** *Multiple choice* offers four options from the same continent, so the wrong answers are plausible. *Typing* uses a built-in keyboard. Matching ignores case, accents and punctuation, and forgives one typo in longer names, but only when no other country is that close: "Ireland" is never accepted for Iceland.
- **10, 25, 50 or all 195 flags per game**, with a best score kept for each combination of mode and length.
- **Resume where you left off.** Progress is saved after every answer, with an atomic write, so a crash can't corrupt it.
- **Light, dark or system theme.**
- **Frosted-glass UI.** Panels refract and blur a backdrop of ribbons in the current flag's colours.

## How it works

```
            Android                                    iOS
NativeActivity ──► android/                UIKit + MTKView ──► ios/
  lifecycle, input looper, vsync,            lifecycle, touches, safe areas,
  EGL, JNI                                   haptics, saving
          │                                          │
          │                                       ffi.rs     C API (ios/include/flagguesser.h)
          └────────────────────┬─────────────────────┘
                               ▼
                 ui/           immediate-mode screens → draw::Frame (a list of commands)
                               │
          ┌────────────────────┴─────────────────────┐
          ▼                                          ▼
        gl.rs                                     ffi.rs ──► Renderer.swift
  OpenGL ES 3, shaders/*                    quads, textures  Metal, Shaders.metal
          ▲                                          ▲
          └────────────────────┬─────────────────────┘
                 raster.rs     one texture per flag/text/icon
                               ▲
     pack.rs ──► vector.rs / text.rs   decode vector drawings, rasterise with tiny-skia
```

- **One thread.** Lifecycle callbacks, input and rendering all run on the main thread (`ALooper` and `AChoreographer` callbacks on Android, UIKit and `MTKView` on iOS), so there is no shared state and nothing to lock.
- **Frames only when needed.** The ribbons drift while you play and ease to a stop after 30 seconds without input. Once every animation has settled, the app stops asking for frames until the next touch.
- **No per-vertex data.** Every draw is a quad expanded from the vertex index. The screen is never cleared either, because the backdrop shader paints every pixel.
- **Glass without an offscreen pass.** The backdrop is a pure function of position and blur radius (`shaders/common.glsl`). Glass panels evaluate that same function at refracted, blurred coordinates instead of sampling a framebuffer, so frosting costs one pass ([`shaders/panel.frag`](shaders/panel.frag)). [`Shaders.metal`](ios/Shared/Shaders.metal) is a port of the same functions, and a test compares what it draws with the OpenGL screenshots in `docs/`.
- **Compact vector art.** Each flag is a list of fills and clip paths with zigzag-varint delta coordinates, compressed with zopfli. A plain tricolour takes about 40 bytes and the median flag 167 bytes. The most detailed coat of arms (Peru's) takes 54 KB. The format is documented in [`src/vector.rs`](src/vector.rs) and [`src/pack.rs`](src/pack.rs).
- **Text without a font engine.** Manrope's outlines for the characters the app uses are baked into the pack with their kerning pairs, and laid out and rasterised by [`src/text.rs`](src/text.rs).
- **Platform-independent core.** Everything except `src/android/` and `ios/` builds and tests on any host. The UI emits draw commands rather than calling a graphics API, so the tests play whole games through simulated taps.

## Building the APK

You need [rustup](https://rustup.rs), and an Android SDK with build-tools, platform 35 or newer, and the NDK. Android Studio's SDK Manager installs all three.

```sh
rustup target add aarch64-linux-android armv7-linux-androideabi
./build.sh                      # → flag-guesser.apk
adb install -r flag-guesser.apk
```

`build.sh` finds the SDK in `ANDROID_HOME` or the default locations. It cross-compiles the library for arm64 and 32-bit ARM, builds resources with `aapt2`, then aligns and signs the APK, all without Gradle. Without `KEYSTORE`/`KEYSTORE_PASS`/`KEY_ALIAS` set, it signs with the local debug key.

Every push to `main` is checked and built by [GitHub Actions](.github/workflows/build.yml), which uploads a debug-signed APK and an unsigned iOS app as artifacts.

### Releases

Pushing a tag such as `v1.0.0` runs the [release workflow](.github/workflows/release.yml). It checks that the tag matches the version in `Cargo.toml`, the Android manifest and the Xcode project, then publishes a GitHub release with the APK, signed with your release key, and the unsigned iOS app.

The key is made once. `openssl` asks for a new password, and `gh` asks for the same one:

```sh
openssl req -x509 -newkey rsa:4096 -sha256 -days 10000 -nodes -subj "/CN=Flag Guesser" -keyout /dev/stdout -out /dev/stdout | openssl pkcs12 -export -name flagguesser -out release.keystore
gh secret set ANDROID_KEYSTORE_BASE64 < <(base64 -i release.keystore)
gh secret set ANDROID_KEYSTORE_PASSWORD
gh secret set ANDROID_KEY_ALIAS --body flagguesser
```

Keep `release.keystore` and its password somewhere safe and out of the repository. Every future update must be signed with the same key.

## Building the iOS app

You need a Mac (Apple silicon to run it in the simulator), [rustup](https://rustup.rs), and Xcode with its Metal toolchain. The project is made with Xcode 27.

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
xcodebuild -downloadComponent MetalToolchain    # once, if Xcode doesn't have it yet
./build-ios.sh                                  # → target/ios/…/FlagGuesser.app, for the simulator
xcrun simctl install booted target/ios/Build/Products/Release-iphonesimulator/FlagGuesser.app
xcrun simctl launch booted gr.flagguesser
```

`./build-ios.sh ipa` builds `flag-guesser.ipa` for iPhones, the same unsigned file as in a release.

To run it on an iPhone (iOS 17 or later), open `ios/FlagGuesser.xcodeproj`, choose your team under *Signing & Capabilities*, and press Run. Xcode builds the Rust core itself, through [`ios/build-rust.sh`](ios/build-rust.sh).

The Swift side is a thin shell around the C API in [`src/ffi.rs`](src/ffi.rs). It passes in touches, the screen size, the safe area and dark mode, and gets back a list of quads to draw and effects to carry out (save, vibrate, change the status bar).

## Development

```sh
cargo test --workspace                      # game rules, answer matching, UI flows, asset tooling
cargo test --features headless --test render   # Linux + Mesa: render a real frame off-screen
cargo check --features android-check        # type-check the Android glue on any host
cargo run --release --example screenshots --features headless   # Linux + Mesa: regenerate docs/*.png
```

On a Mac, this draws the same screens with Metal and compares them with `docs/*.png`:

```sh
xcodebuild test -project ios/FlagGuesser.xcodeproj -scheme FlagGuesser \
  -destination 'platform=iOS Simulator,name=iPhone 18 Pro Max'
```

### Assets

`assets/pack.bin` is generated from `assets/src`:

| Path | Contents |
| --- | --- |
| `assets/src/flags/*.svg` | one SVG per flag (a strict subset: absolute paths, solid fills, clip paths) |
| `assets/src/flags.txt` | names and aliases, the backdrop palette, and pack order (grouped by continent) |
| `assets/src/icons/*.svg` | UI icons |
| `assets/src/fonts/*.glyphs` | Manrope glyph outlines and kerning |

```sh
cargo xtask pack     # assets/src → assets/pack.bin
cargo xtask check    # verify pack.bin is up to date (byte-identical)
cargo xtask unpack   # assets/pack.bin → assets/src
```

To add or fix a flag, edit its SVG (or write a new one that is 8192 units wide), add a line to `flags.txt`, and run `cargo xtask pack`.

## Project layout

```
src/
  android/     NativeActivity entry point, NDK and JNI bindings
  draw.rs      draw commands and geometry
  ffi.rs       C API for the iOS app
  game.rs      rules, answer matching, save format
  gl.rs        OpenGL ES 3 renderer
  pack.rs      asset pack reader
  raster.rs    textures for both renderers
  scenes.rs    the screens in docs/, for screenshots and tests
  text.rs      glyph layout and rasterisation
  ui/          app state, input and animation; widgets; one module per screen
  vector.rs    vector drawing decoder and rasteriser
  headless.rs  off-screen EGL context for tests and screenshots
shaders/       GLSL, shared prelude + one file per program
android/       manifest, theme and adaptive icon
ios/           Xcode project: Swift app, Metal renderer and its tests
assets/        pack.bin and its sources
xtask/         asset packer
examples/      headless screenshot renderer
tests/         off-screen render test
```

## Licences

The code is MIT licensed (see [LICENSE](LICENSE)). The MIT licence covers the code only, not the flag artwork or the font.

The flag artwork is derived from the national flag SVGs on [Wikimedia Commons](https://commons.wikimedia.org/wiki/Category:SVG_flags_of_countries), which are in the public domain or exempt from copyright.

Manrope is © The Manrope Project Authors and is used under the [SIL Open Font License 1.1](assets/src/fonts/OFL.txt).
