//! Flag Guesser: a flag quiz for Android and iOS.
//!
//! The crate is split so that everything except the platform glue builds
//! and tests on any host:
//!
//! - [`pack`], [`vector`], [`text`]: the embedded asset pack, its vector
//!   drawings and the Manrope glyphs, rasterised with tiny-skia.
//! - [`game`]: rules, answer matching and the save file.
//! - [`ui`] builds a [`draw::Frame`] of commands each frame.
//! - [`raster`] turns flags, text and icons into images for the renderer.
//! - `gl` draws a frame with OpenGL ES 3 (Android and the `headless` feature).
//! - `android` is the NativeActivity entry point.
//! - `ffi` is the C API that the iOS app in `ios/` is built on.

#[cfg(any(target_os = "android", feature = "android-check"))]
mod android;
pub mod draw;
#[cfg(any(target_os = "ios", test))]
mod ffi;
pub mod game;
#[cfg(any(target_os = "android", feature = "headless", feature = "android-check"))]
pub mod gl;
#[cfg(feature = "headless")]
pub mod headless;
pub mod pack;
pub mod raster;
#[cfg(feature = "scenes")]
pub mod scenes;
pub mod text;
pub mod ui;
pub mod vector;
