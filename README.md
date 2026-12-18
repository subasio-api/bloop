# Bloop

Transfer files and folders between macOS and Windows with a Tauri desktop app or the standalone Rust CLI. The desktop also offers temporary browser access for phones. No account or blob store is required.

## Develop

Install stable Rust with Cargo, Clippy and rustfmt, plus Node 22.12+ and npm. On macOS install Xcode Command Line Tools. On Windows use the MSVC Rust toolchain, Visual Studio C++ Build Tools with a Windows SDK, and WebView2. Run from the repository root. If rustup is missing from your shell path on macOS, run `source "$HOME/.cargo/env"`.

```sh
npm ci
npm run tauri dev
```

Use the native window for desktop commands. Vite alone has no access to the engine. Close hides Bloop in the tray. Quit from the tray menu to exit. Allow local network access on private networks when prompted.

```sh
npm run build
cargo fmt --all --check
cargo check --workspace
cargo clippy --workspace -- -D warnings
cargo test --workspace
```

## Package on the target OS

```sh
npm run tauri build -- --bundles dmg       # macOS
npm run tauri build -- --bundles nsis,msi  # Windows
cargo build --release -p transfer-cli     # either OS
```

Installers land under `target/release/bundle/{dmg,nsis,msi}`. Give a friend the matching OS and CPU build of `target/release/bloop` or `bloop.exe`. These local builds do not require updater keys. Distribution signing and notarization are separate release steps.

```sh
bloop send ./movie.mov ./photos
bloop receive 'bloop1-…'
bloop nearby
bloop --offline send ./movie.mov
```

Keep the sender running. Copy its entire ticket to the receiver privately. Compare the sender’s safety ID before accepting. The CLI saves to Downloads and prompts on stdin. `nearby` listens until Ctrl+C. Put `--offline` before any command to disable external lookup and relays. Desktop and CLI keep separate identities. Relaunch an interrupted CLI command with the same inputs to reuse verified chunks. Desktop restores pending jobs at launch.

## Sharing and storage

- Drop files on a nearby peer or stage them first. Paste copied files, images or text with Cmd/Ctrl+V. A ticket grants access to its selection until completion or cancellation. Never put a ticket into a browser or search engine. Use **Phone & browser** for a browser URL.
- Desktop and CLI use iroh's authenticated QUIC transport, including on relays. Normal mode uses n0 discovery and relays. Offline mode uses direct IP addresses and local mDNS. Private and link-local IP paths are labeled LAN by address range. An access point can block local discovery or direct traffic. Use a ticket in normal mode when that happens.
- **The phone bridge uses unencrypted HTTP.** Use a trusted private Wi-Fi network or hotspot. Anyone who obtains the URL can upload and download staged files until you close the session. Stage individual files for downloads. Leave the selection empty for uploads only. The browser cannot bypass Wi-Fi client isolation.
- Trusted devices are matched by full public key. Verify both devices before enabling automatic acceptance. The six-character ID is a quick visual check. State resides under `~/Library/Application Support/Bloop` or `%LOCALAPPDATA%\Bloop`. Protect this directory. It holds the identity, settings, clipboard exports, pending job credentials and checkpoints.
- Bloop hashes sources before sharing. Keep them unchanged until completion. Incoming files use adjacent `.part` files and are published individually after verification. Existing different files are preserved. Resolve a conflict by moving the existing file aside and retrying. Cancel leaves partial data for later resume. Symlinks, path traversal, reserved `.part` names and duplicate sanitized names are rejected.

## OS shortcuts

On Windows run `./scripts/install-send-to.ps1 -Executable 'C:\path\to\bloop-desktop.exe'` in PowerShell, pointing at the installed desktop executable. Remove Bloop.lnk from shell:sendto to uninstall. On macOS install Bloop.app, create an Automator Quick Action receiving files or folders in Finder, add Run Shell Script, pass input as arguments, and use the contents of [send-macos.sh](scripts/send-macos.sh). Save as Send with Bloop.

## Four-device checks before release

1. Disconnect the home router’s WAN. Enable Offline only on both computers. Drop a nested folder on a peer, interrupt Wi-Fi mid-file, reconnect and compare hashes.
2. Connect the computer to an iPhone hotspot. Scan Phone & browser, send a large video both ways in Safari, compare sizes and hashes and confirm closing the modal revokes the URL.
3. On eduroam, use normal mode and exchange a ticket between Mac and Windows. Check the reported path, RTT, acceptance and completion, including after switching access points.
4. On a friend’s computer run `bloop receive '<ticket>'` against a new desktop share. Compare the ID, approve and verify the file in Downloads. Retry the completed ticket and confirm it is unavailable.

## Queuing to an offline computer

Save the other computer in Settings. If discovery is blocked, use Copy my device code on the destination and paste it into the sender's Settings. Device codes carry the public key and current local IP candidates. Exchange them privately. Use a fresh code if the network changes and discovery is unavailable. Forgetting a saved computer also revokes its auto-accept setting. Cancel outstanding jobs separately.

On the destination, compare safety IDs before trusting the sender and opt into Start in tray at login. Drag files onto the saved computer even when it is offline. The sender persists the job and retries when Bloop runs. Leave originals unchanged. There is no cloud spool and both computers must be awake, signed in and running Bloop at the same time. Close hides the window. Quit stops delivery until relaunch.

Ethernet, Thunderbolt networking, USB network adapters and OS-provided Bluetooth PAN can carry QUIC when configured as reachable IP networks. A charging cable or pairing over Bluetooth alone does not establish an IP route. Use Offline only on both computers for a local link. Iroh prefers direct routes and uses biased round-trip time to choose among them. This does not measure bandwidth. Browser QR codes only appear in Phone & browser. Native tickets are private text for Bloop.

The portable x64 Windows ZIP includes Bloop.exe, bloop-cli.exe and WebView2Loader.dll. Extract together before launching. The included PowerShell shortcut helper takes the full path to Bloop.exe.
