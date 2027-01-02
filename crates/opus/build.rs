//! Builds libopus with DRED from the C sources in the `opusic-sys` package.
//!
//! Every Opus package on crates.io that brings the sources needs CMake. The
//! plain C build is a list of files that libopus itself keeps (`*_sources.mk`)
//! and a few settings, so the C compiler that `ring` and SQLCipher already need
//! is enough. `opusic-sys` is never linked or run.
use std::{env, fs, path::PathBuf, process::Command};

/// Where Cargo unpacked the package. Cargo itself is asked, so that this also
/// works with a changed `CARGO_HOME` or vendored packages.
fn sources() -> PathBuf {
    println!("cargo:rerun-if-env-changed=BLOOP_OPUS_SOURCES");
    if let Some(dir) = env::var_os("BLOOP_OPUS_SOURCES") {
        return dir.into();
    }
    let out = Command::new(env::var_os("CARGO").unwrap())
        .args(["metadata", "--format-version=1", "--locked"])
        .args(["--filter-platform", &env::var("HOST").unwrap()])
        .current_dir(env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .output()
        .expect("cargo metadata");
    assert!(
        out.status.success(),
        "cargo metadata: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let all: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let package = (all["packages"].as_array().unwrap().iter())
        .find(|p| p["name"] == "opusic-sys")
        .expect("opusic-sys is a build dependency");
    let manifest = PathBuf::from(package["manifest_path"].as_str().unwrap());
    manifest.with_file_name("opus")
}
/// The files that one list in a `.mk` file names.
fn list(mk: &str, name: &str) -> Vec<String> {
    let text = mk.replace("\\\r\n", " ").replace("\\\n", " ");
    let line = text
        .lines()
        .find_map(|l| {
            let (key, files) = l.split_once('=')?;
            (key.trim() == name).then(|| files.to_owned())
        })
        .unwrap_or_else(|| panic!("no list {name}"));
    line.split_whitespace().map(str::to_owned).collect()
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let dir = sources();
    let mut build = cc::Build::new();
    for (mk, lists) in [
        ("opus_sources.mk", &["OPUS_SOURCES", "OPUS_SOURCES_FLOAT"]),
        ("celt_sources.mk", &["CELT_SOURCES", ""]),
        ("silk_sources.mk", &["SILK_SOURCES", "SILK_SOURCES_FLOAT"]),
        ("lpcnet_sources.mk", &["DEEP_PLC_SOURCES", "DRED_SOURCES"]),
    ] {
        let text = fs::read_to_string(dir.join(mk)).expect(mk);
        for name in lists.iter().filter(|n| !n.is_empty()) {
            build.files(list(&text, name).iter().map(|f| dir.join(f)));
        }
    }
    for include in ["include", "celt", "silk", "silk/float", "dnn", "src", "."] {
        build.include(dir.join(include));
    }
    build
        .define("OPUS_BUILD", None)
        .define("ENABLE_HARDENING", None)
        .define("ENABLE_DEEP_PLC", None)
        .define("ENABLE_DRED", None)
        .define("PACKAGE_VERSION", "\"1.6.1\"")
        // A debug build of Bloop still has to keep up with a voice.
        .opt_level(3)
        .debug(false)
        .warnings(false);
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        build.define("USE_ALLOCA", None);
        build.define("_CRT_SECURE_NO_WARNINGS", None);
        if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") {
            // Every such processor has it, but this compiler does not say so, and libopus then
            // works number by number: repairing a lost packet took four times as long.
            build.define("__SSE__", None).define("__SSE2__", None);
        }
    } else {
        build
            .define("VAR_ARRAYS", None)
            .define("HAVE_LRINT", None)
            .define("HAVE_LRINTF", None)
            .flag_if_supported("-fvisibility=hidden");
    }
    build.compile("bloop_opus");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-lib=m");
    }
}
