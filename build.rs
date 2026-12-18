fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // The headless renderer links Mesa's EGL and GLES directly. Distros ship
    // only the versioned sonames unless the -dev packages are installed.
    if std::env::var_os("CARGO_FEATURE_HEADLESS").is_some()
        && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
    {
        println!("cargo:rustc-link-arg=-l:libEGL.so.1");
        println!("cargo:rustc-link-arg=-l:libGLESv2.so.2");
    }
}
