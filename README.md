# Bloop

Transfer files and folders between macOS and Windows with a Tauri desktop app or the standalone Rust CLI. The desktop also offers temporary browser access for phones. No account or blob store is required.

## Install and update

[Download the latest desktop release](https://github.com/subasio-api/bloop/releases/latest)

- **Mac with Apple silicon** — Choose the aarch64 DMG and drag Bloop into Applications.
- **Windows x64** — Choose the setup EXE for a standard installation or the MSI for managed installation.

Quit Bloop from the tray before manually replacing an older version. Versions through 0.3.0 need one manual upgrade. Starting with 0.4.0, Bloop checks for updates at launch and every six hours outside offline-only mode. A ready, verified update installs when you choose **Quit Bloop** from the tray with transfers and phone sharing stopped. Closing the window keeps Bloop running.

The updater verifies signatures and version numbers. These builds lack Apple notarization and Windows publisher certificates, so your OS may warn or block installation. Only download installers from this repository. The archive, signatures and latest.json are for the updater.

Maintainers can follow the [one-command release guide](RELEASING.md).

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
bloop doctor
bloop doctor 'DEVICE_CODE'
bloop --offline send ./movie.mov
```

Keep the sender running. Copy its entire ticket to the receiver privately. Compare the sender’s safety ID before accepting. The CLI saves to Downloads and prompts on stdin. `nearby` listens until Ctrl+C. Put `--offline` before any command to disable external lookup and relays. Desktop and CLI keep separate identities. Relaunch an interrupted CLI command with the same inputs to reuse verified chunks. Desktop restores pending jobs at launch.

## Sharing and storage

- Drop files on a nearby peer or stage them first. Paste copied files, images or text with Cmd/Ctrl+V. A ticket grants access to its selection until completion or cancellation. Never put a ticket into a browser or search engine. Use **Phone & browser** for a browser URL.
- Desktop and CLI use iroh's authenticated QUIC transport, including on relays. Normal mode uses n0 discovery and relays. Offline mode uses direct IP addresses and local mDNS. Direct IP paths are labeled Direct, not assumed to be on the same LAN. The connection badge opens diagnostics for the relay and local discovery. Saved devices are checked using an authenticated handshake, independently of mDNS. An access point can block local discovery or direct traffic. Use a device code or ticket in automatic mode when that happens.
- **The phone bridge uses unencrypted HTTP.** Use a trusted private Wi-Fi network or hotspot. Anyone who obtains the URL can upload and download staged files until you choose Stop sharing, quit Bloop or reach 12 hours. Hiding the window leaves the session active. Stage individual files for downloads. Leave the selection empty for uploads only. The browser cannot bypass Wi-Fi client isolation. Choose the hotspot/Wi-Fi interface in Phone & browser when the computer has several adapters.
- Trusted devices are matched by full public key. Verify both devices before enabling automatic acceptance. Compare all four groups of the 16-character safety ID independently on both screens. Names are unverified. State resides under `~/Library/Application Support/Bloop` or `%LOCALAPPDATA%\Bloop`. Protect this directory. It holds the identity, settings, clipboard exports, pending job credentials and checkpoints.
- Bloop hashes sources before sharing. Keep them unchanged until completion. Incoming files use adjacent `.part` files and are published individually after verification. Existing different files are preserved. Resolve a conflict by moving the existing file aside and retrying. Cancel leaves partial data for later resume. Symlinks, path traversal, reserved `.part` names and duplicate sanitized names are rejected.

## OS shortcuts

On Windows run `./scripts/install-send-to.ps1 -Executable 'C:\path\to\bloop-desktop.exe'` in PowerShell, pointing at the installed desktop executable. Run scripts/remove-send-to.ps1 to remove the per-user context menu and Send To shortcut. On macOS install Bloop.app, run `python3 scripts/finder-action.py` and open `target/Send with Bloop.workflow` to install the Finder Quick Action. Alternatively, create an Automator Quick Action receiving files or folders in Finder, add Run Shell Script, pass input as arguments, and use the contents of [send-macos.sh](scripts/send-macos.sh). Save as Send with Bloop.

## Four-device checks before release

1. Disconnect the home router’s WAN. Enable Offline only on both computers. Drop a nested folder on a peer, interrupt Wi-Fi mid-file, reconnect and compare hashes.
2. Connect the computer to an iPhone hotspot. Scan Phone & browser, send a large video both ways in Safari, compare sizes and hashes and confirm closing to tray keeps the URL active and Stop sharing revokes it.
3. On eduroam, use normal mode and exchange a ticket between Mac and Windows. Check the reported path, RTT, acceptance and completion, including after switching access points.
4. On a friend’s computer run `bloop receive '<ticket>'` against a new desktop share. Compare the ID, approve and verify the file in Downloads. Retry the completed ticket and confirm it is unavailable.

## Queuing to an offline computer

Open Devices on the sender. Match the ID on the receiving screen and choose Save. Repeat on the other computer for two-way sending. Use Apply to set a private local name and comma-separated groups. Filter groups on the send screen. The nearby name in Settings takes effect on restart. If discovery is blocked, use Copy my device code on the destination and paste it under Devices → Can’t find a computer?. Device codes carry the public key, current direct IP candidates (including public campus IPs), and available default relay hints. Exchange them privately. Older versions understand identity-only codes and tickets but not the new relay-bearing device code; upgrade both computers for the full workflow. Save after comparing the displayed safety ID. Bloop refreshes address lookup after failed attempts; copying a fresh code can help when infrastructure lookup is unavailable. Forgetting a saved computer also revokes its auto-accept setting. Cancel outstanding jobs separately.

On the destination, compare safety IDs before trusting the sender and opt into Start in tray at login. Drag files onto the saved computer even when it is offline. The sender persists the job and retries when Bloop runs. Leave originals unchanged. There is no cloud spool and both computers must be awake, signed in and running Bloop at the same time. Close hides the window. Quit stops delivery until relaunch.

Ethernet, Thunderbolt networking, USB network adapters and OS-provided Bluetooth PAN can carry QUIC when configured as reachable IP networks. Bloop does not implement hardware-level Bluetooth discovery, Wi-Fi Direct or Apple Wireless Direct Link (AWDL). Nearby means local IP multicast discovery, not physical proximity. A charging cable or pairing over Bluetooth alone does not establish an IP route. Use Offline only on both computers for a local link. Iroh prefers direct routes and uses biased round-trip time to choose among them. This does not measure bandwidth. Browser QR codes only appear in Phone & browser. Native tickets are private text for Bloop.

The portable x64 Windows ZIP includes Bloop.exe, bloop-cli.exe and WebView2Loader.dll. Extract together before launching. The included PowerShell shortcut helper takes the full path to Bloop.exe.


## Automation

The tray's Drop files command opens a small floating shelf. Dropping a selection opens the recipient picker. Open a UTF-8 text file containing one Bloop ticket with extension `.bloop` to review it before requesting the transfer.

Enable the clipboard shortcut in Settings. Cmd/Ctrl+Shift+B sends clipboard files, text or images to the last saved computer selected for a send. Sending to an unsaved computer clears the shortcut target. Copied screenshots and notes remain in the clipboard folder under Bloop's data directory.

```sh
bloop send --to 'DEVICE_CODE' ./movie.mov
bloop watch ./Outbox --to 'DEVICE_CODE'
```

Use a dedicated folder. Watch sends existing and new top-level regular files to the specified computer. Finish files outside the folder, then move them in atomically. Hidden files, links and common temporary extensions are skipped. Watch records successful per-recipient manifest IDs in the CLI data directory. Originals remain in place. Stop with Ctrl+C. The CLI has its own identity. Confirm its safety ID before enabling auto-accept. Avoid watching Downloads or any shared incoming folder.

Browser access uses HTTP on a private network. A browser can request byte ranges while the same session stays open. Changed files are rejected when size or modification time changes. HTTP does not authenticate the sender or guarantee recovery after a reload. Use the desktop app for sensitive files.


## Phone batches

Select **Photos only** or choose individual files. Prepare one ZIP, then download it once. In iPhone Files, uncompress it, select all images inside, then use Share → Save Images when available. Bloop retains one prepared batch and needs temporary disk space on the computer. Sent items are unchecked on the same browser session. Recheck any item to retry. A sent label cannot confirm Photos or Files saved it.

[Phone flow screenshots, tests and limitations](docs/audit/phone/README.md)

[Connectivity audit, architecture and two-computer release test matrix](docs/audit/connectivity.md)
