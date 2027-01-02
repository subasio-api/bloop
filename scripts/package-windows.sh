#!/bin/sh
# Run after building with the GNU Windows target and tauri/custom-protocol.
set -eu
src=target/x86_64-pc-windows-gnu/release
out=target/Bloop-Windows-x64
mkdir -p "$out"
cp "$src/bloop-desktop.exe" "$out/Bloop.exe"
cp "$src/bloop.exe" "$out/bloop-cli.exe"
cp "$HOME"/.cargo/registry/src/*/webview2-com-sys-0.39.1/x64/WebView2Loader.dll "$out/"
cp scripts/Windows.txt "$out/Readme.txt"
(cd "$out" && zip -q -9 ../Bloop-Windows-x64.zip Bloop.exe bloop-cli.exe WebView2Loader.dll Readme.txt)
unzip -tq target/Bloop-Windows-x64.zip
