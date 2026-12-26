#!/bin/sh
# Build the phone web app into web/dist. Needs the wasm32-unknown-unknown target
# and wasm-bindgen-cli 0.2.130, the version in crates/phone/Cargo.toml.
set -eu
cd "$(dirname "$0")/.."
# Apple's ar cannot pack WebAssembly objects. Rust's own can
# (rustup component add llvm-tools).
if [ "$(uname)" = Darwin ]; then
  AR_wasm32_unknown_unknown=$(find "$(rustc --print sysroot)" "${RUSTUP_HOME:-$HOME/.rustup}/toolchains" -name llvm-ar 2>/dev/null | head -1)
  export AR_wasm32_unknown_unknown
fi
# `build-web.sh engine` skips the slow size work, for trying a change.
[ "${1:-}" = engine ] || export CARGO_PROFILE_RELEASE_LTO=true CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_STRIP=debuginfo
cargo build --release --locked --target wasm32-unknown-unknown -p phone
wasm-bindgen --target web --out-dir web/engine "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/phone.wasm"
[ "${1:-}" = engine ] || npm run build:web
