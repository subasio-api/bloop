//! Builds the part that talks to the Mac's own frameworks.
fn main() {
    println!("cargo:rerun-if-changed=src/mac.m");
    #[cfg(feature = "capture")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("src/mac.m")
            .flag("-fobjc-arc")
            .flag("-Wno-unused-parameter")
            .flag("-Wno-unguarded-availability-new")
            .compile("bloopscreen");
        // ScreenCaptureKit is not here: it is loaded when somebody shares.
        for name in [
            "AppKit",
            "CoreGraphics",
            "CoreMedia",
            "CoreVideo",
            "VideoToolbox",
        ] {
            println!("cargo:rustc-link-lib=framework={name}");
        }
    }
}
