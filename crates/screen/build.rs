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
        // `@available` calls a helper in clang's own library, which Rust does
        // not link. Without it an app built for macOS 11 does not link.
        let resources = std::process::Command::new("clang")
            .arg("--print-resource-dir")
            .output()
            .expect("clang runs");
        let resources = String::from_utf8(resources.stdout).expect("a path");
        println!("cargo:rustc-link-search={}/lib/darwin", resources.trim());
        println!("cargo:rustc-link-lib=static=clang_rt.osx");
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
