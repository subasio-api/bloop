# Bloop

Transfer files and folders between macOS and Windows with a Tauri desktop app or the standalone Rust CLI. The desktop also offers temporary browser access for phones. No account or blob store is required.

## Install and update

[Download the latest desktop release](https://github.com/subasio-api/bloop/releases/latest)

- **Mac with Apple silicon** — Choose the aarch64 DMG and drag Bloop into Applications.
- **Windows x64** — Choose the setup EXE for a standard installation or the MSI for managed installation.

Quit Bloop from the tray before manually replacing an older version. Versions through 0.3.0 need one manual upgrade. Starting with 0.4.0, Bloop checks for updates at launch and every six hours outside offline-only mode. A ready, verified update installs when you choose **Quit Bloop** from the tray with transfers and phone sharing stopped. Closing the window keeps Bloop running.

The updater verifies signatures and version numbers. These builds lack Apple notarization and Windows publisher certificates, so your OS may warn or block installation. Only download installers from this repository. The archive, signatures and latest.json are for the updater.

Maintainers can follow the [one-command release guide](RELEASING.md).

## In progress for 0.5.0 (not released, not tested on real devices)

This section describes work in this repository that has only passed automated checks (Rust unit tests, mocked-origin Playwright tests in phone and desktop sizes, and builds). None of it has been tried on real Macs, Windows PCs or iPhones, between two networks, or against a running relay. Do not treat it as a release note.

- **People and trust.** Devices sit under a person, and each person has a tier: My device, Trusted friend, Known contact or One-time guest. Per-person switches (accept automatically, hold while away, clipboard) appear only where the tier allows them. A changed identity key shows a warning and locks that person's switches until you confirm or reject it; it is never accepted silently. Mute, Pause holding, Revoke (for one device) and Remove (for a whole person) are each a single button in Manage devices. Devices saved by 0.4.2 load as one-device people, with nothing changed on the other side.
- **Away holding.** If a trusted friend who may leave files gets no answer within 60 seconds (Settings offers 30 seconds to 10 minutes), the files go to `Held.noindex` in Bloop's data folder instead. Held files are encrypted with a key per transfer, readable only by your user account, and skipped by Spotlight and Windows Search. That key sits beside the files, so this keeps held files out of searches, previews and recovery after deletion; it does not protect them from someone who can already read your files. Limits: 2 GB per person and 10 GB in total, held for 7 days, all adjustable. When you return, **Ready to accept** lets you tick the files you want. Unticked files are deleted without being saved.
- **Previews and choosing files.** A request lists every file with its size and, from 0.5.0 senders, small previews of up to 32 KB each. For live transfers only the ticked files are asked for. The extra data rides after the existing message, so 0.4.2 devices ignore it.
- **Notes, replies and history.** A transfer can carry a short note, and the other side can reply from the request or from history. History shows the person and device, the route used, the files, and **Send again**, which flags files that were moved or deleted.
- **Phone web app.** Pairing, sending, receiving, held files, history and devices. During a transfer it asks you to keep Bloop open and keeps the screen on where the browser allows it, because iPhone Safari pauses pages in the background. The web address is still to be decided (see above).
- **Your own relay.** Building with `BLOOP_RELAYS` makes Bloop try your relay before the public ones, and Settings prepares the relay's allowlist. Device codes never name your relay, so 0.4.2 devices can still read them. Each device waits on your relay as its home relay. If your relay doesn't answer within 8 seconds of starting, the device uses the public relays. On the desktop, a relay that stays unreachable for 45 seconds while Bloop runs also moves it to the public relays, once no files are moving; the phone web app does the same once all its transfers have ended. While on the public relays, the device asks your relay again in the background (after 1 minute, then less often, at most every 30 minutes) and moves back once it answers and nothing is moving. Bloop 0.4.2 devices reach a device with your relay as home only directly, not through a relay. See [relay/README.md](relay/README.md). No relay has been deployed and no speed has been measured.
- **Modules.** Settings lists Bloop Message and Bloop Interact as off. Neither is in this version.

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

- Drop files on a nearby peer or stage them first. Paste copied files, images or text with Cmd/Ctrl+V. A ticket grants access to its selection until completion or cancellation. Never put a ticket into a browser or search engine. Use **Connect a phone** for the phone app, or **Phone without internet** inside it for a browser URL.
- **Connect a phone** shows a QR code for the phone web app and a one-time pairing code. A phone you connect this way shows a phone icon under **Send to**; Devices has a switch for any other device. The address comes from `BLOOP_WEB_ORIGIN` at build time. It must be a plain `https://host[:port]` address and is permanent: browser storage, including the phone's identity, belongs to that origin, so changing it disconnects every paired phone. The web build (`web/vite.config.ts`) stops on a malformed value, and also on a missing one when `BLOOP_RELEASE=1`. Without it the desktop says so instead of showing a QR code.
- Desktop and CLI use iroh's authenticated QUIC transport, including on relays. Normal mode uses n0 discovery and relays. Offline mode uses direct IP addresses and local mDNS. Direct IP paths are labeled Direct, not assumed to be on the same LAN. The connection badge opens diagnostics for the relay and local discovery. Saved devices are checked using an authenticated handshake, independently of mDNS. If a saved address stops answering, Bloop looks up a fresh one within seconds, and asks the public relays directly on networks that filter the lookup service. An access point can block local discovery or direct traffic. Connect with a code in automatic mode when that happens.
- **The phone bridge uses unencrypted HTTP.** Use a trusted private Wi-Fi network or hotspot. Anyone who obtains the URL can upload and download staged files until you choose Stop sharing, quit Bloop or reach 12 hours. Hiding the window leaves the session active. Stage individual files for downloads. Leave the selection empty for uploads only. The browser cannot bypass Wi-Fi client isolation. Choose the hotspot/Wi-Fi interface in Phone without internet when the computer has several adapters.
- Trusted devices are matched by full public key. Verify both devices before enabling automatic acceptance. Compare all four groups of the 16-character safety ID independently on both screens. Names are unverified. State resides under `~/Library/Application Support/Bloop` or `%LOCALAPPDATA%\Bloop`. Protect this directory. It holds the identity, settings, clipboard exports, pending job credentials and checkpoints.
- Bloop hashes sources before sharing. Keep them unchanged until completion. Incoming files use adjacent `.part` files and are published individually after verification. Existing files are never replaced: a different file with the same name is saved beside it as `name (2)`. One file that cannot be sent or saved does not stop the others; Bloop lists it and Retry sends only what is missing. A lost connection resumes by itself. Cancel is final and removes unfinished files, while files that already arrived stay. Symlinks, special files and reserved `.part` names are skipped and listed. Files arrive in `Downloads/Bloop` unless you choose another folder, and a transfer that cannot fit on the disk is refused before it starts. A request lists every file and points out programs. A device you have not saved can have one open request at a time; Block it, or turn on **Only saved devices can send to me** in Settings. History is kept on this computer only, and Settings can turn that off. Bloop asks before quitting during a transfer and keeps the computer awake while files are moving. Received files, including phone uploads, are marked like browser downloads so macOS or Windows checks them before they first run.

## OS shortcuts

On Windows run `./scripts/install-send-to.ps1 -Executable 'C:\path\to\bloop-desktop.exe'` in PowerShell, pointing at the installed desktop executable. Run scripts/remove-send-to.ps1 to remove the per-user context menu and Send To shortcut. On macOS install Bloop.app, run `python3 scripts/finder-action.py` and open `target/Send with Bloop.workflow` to install the Finder Quick Action. Alternatively, create an Automator Quick Action receiving files or folders in Finder, add Run Shell Script, pass input as arguments, and use the contents of [send-macos.sh](scripts/send-macos.sh). Save as Send with Bloop.

## Four-device checks before release

1. Disconnect the home router’s WAN. Enable Offline only on both computers. Drop a nested folder on a peer, interrupt Wi-Fi mid-file, reconnect and compare hashes.
2. Connect the computer to an iPhone hotspot. Scan the QR code in Connect a phone > Phone without internet, send a large video both ways in Safari, compare sizes and hashes and confirm closing to tray keeps the URL active and Stop sharing revokes it.
3. On eduroam, use normal mode and exchange a ticket between Mac and Windows. Check the reported path, RTT, acceptance and completion, including after switching access points.
4. On a friend’s computer run `bloop receive '<ticket>'` against a new desktop share. Compare the ID, approve and verify the file in Downloads. Retry the completed ticket and confirm it is unavailable.

## Queuing to an offline computer

Choose **Connect a device** on both computers. One shows a code such as `4821-violet-lantern-moss`; type it on the other. Both computers then save each other, on any network. Bloop asks whether the other computer is your own: if so, its files arrive without asking.

The words never leave either device. They feed a SPAKE2 exchange that is tied to that one encrypted connection, and a code ends after a match, three wrong tries or 10 minutes. The `spake2` crate it uses has not had an independent security audit.

Under Devices you can name, group, pin, block or forget a computer. Forgetting one also stops accepting its files automatically. You can add a short message to any transfer; the other person sees it before accepting. File dates are kept. To connect to an older version of Bloop, use the device codes at the bottom of that window and compare safety IDs before saving. Cancel outstanding jobs separately.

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
