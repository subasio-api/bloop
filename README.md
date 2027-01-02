# Bloop

Transfer files and folders between macOS, Windows and Linux with a Tauri desktop app or the standalone Rust CLI. Phones use the Bloop web app, or temporary browser access on the local network. No account or cloud storage is required.

## Install and update

[Download the latest desktop release](https://github.com/subasio-api/bloop/releases/latest)

- **Mac with Apple silicon** — Choose the aarch64 DMG and drag Bloop into Applications. A release can come out for Windows first; its page then names the newest one for a Mac.
- **Windows x64** — Choose the setup EXE for a standard installation or the MSI for managed installation.
- **Linux x64, new in 1.2.0** — Choose the AppImage, which updates itself, or the deb. Made on Ubuntu 24.04, so it needs a system about that new. Checked automatically only: it was never used on a real Linux computer. Windows and screens can't be shown or used from it, and it doesn't keep the computer awake during a transfer.

Quit Bloop from the tray before manually replacing an older version. Versions through 0.3.0 need one manual upgrade. Starting with 0.4.0, Bloop checks for updates at launch and every six hours outside offline-only mode. From 1.0.0 every update is required: once it is downloaded and verified, Bloop shows a full-screen update screen and starts no new transfers or pairing until you install it. Running transfers finish first. Closing the window keeps Bloop running.

The updater verifies signatures and version numbers. These builds lack Apple notarization and Windows publisher certificates, so your OS may warn or block installation. Only download installers from this repository. The archive, signatures and latest.json are for the updater.

Maintainers can follow the [one-command release guide](RELEASING.md).

## What is new in 0.6.0

Automated checks cover what is below: Rust tests between two real engines, and browser tests. The release candidate was also tried on a real Mac, Windows PC and iPhone, and against 0.4.2 ([DEVICE_TESTS.md](DEVICE_TESTS.md)). Android has not been tried.

- **Phone app.** Open <https://subasio-api.github.io/bloop/> on an iPhone and add it to the Home Screen. It pairs with the same short code, then sends, receives, keeps a history and replies. Keep Bloop on screen while files move: iPhone Safari pauses pages in the background.
- **Faster transfers (`bloop/2`).** Sending starts at once instead of reading every file first. Small files travel in bundles: 5,000 of them moved at about 60 MB/s between two engines on one Mac, up from about 8. An interrupted file continues from its last verified piece, and starts over by itself if the beginning changed. With a 0.4.2 device Bloop uses `bloop/1` automatically.
- **People and trust.** Devices sit under a person, and each person has a tier: My device, Trusted friend, Known contact or One-time guest. Two switches, accept automatically and hold while away, appear only where the tier allows them. A changed identity key shows a warning and locks that person's switches until you confirm or reject it. Mute, Pause holding, Revoke (one device) and Remove (a person) are single buttons in Manage devices. Devices saved by 0.4.2 load as one-device people.
- **Away holding.** If someone you allowed gets no answer within 60 seconds (Settings offers 30 seconds to 10 minutes), the files go to `Held.noindex` in Bloop's data folder instead. Held files are encrypted with a key per transfer, readable only by your user account, and skipped by Spotlight and Windows Search. The key sits beside the files, so this does not protect them from someone who can already read your files. Limits: 2 GB per person and 10 GB in total, held for 7 days, all adjustable. **Ready to accept** lets you tick the files you want. Unticked files are deleted without being saved. If the disk is full, nothing is lost: the files stay held. Dates are kept, and programs stay programs only from your own devices.
- **Previews and choosing files.** A request lists every file with its size and small previews from saved devices. Only the ticked files are asked for.
- **Notes, replies and history.** A transfer can carry a short note, and the other side can reply. History shows the person, the device, the route and the files. **Send again** names files that were moved or deleted.
- **Slow relays are named.** When a large transfer runs over a shared public relay, Bloop says so and suggests the same Wi-Fi or a hotspot.
- **Your own relay.** Run one of your own ([relay/README.md](relay/README.md)). Type its address in Settings, or build with `BLOOP_RELAYS`. Bloop tries it before the public ones and goes back to it once it answers and nothing is moving. Device codes never name your relay. Bloop 0.4.2 devices reach a device with your relay as home only directly. No relay is deployed.

### Free, with no servers of ours

There is no account, subscription, telemetry or Bloop server. Files go from device to device, end-to-end encrypted. GitHub hosts the downloads and, on GitHub Pages, the phone app's static files; no file you send passes through either. (The optional notice to a closed phone goes through the phone maker's notification service, with no content.) Finding devices and the fallback relays use iroh's free public services, which are rate limited and come with no guarantee.

### New in 1.0.0

The phone app at <https://subasio-api.github.io/bloop/> has all of this. A computer needs Bloop 1.0.0 for it too; [Releases](https://github.com/subasio-api/bloop/releases) shows whether that download is out yet. Send, Messages, Calls and Reach each have a place in the app, two phones can send each other files and messages, and all optional parts are off until turned on.

| Version | Branch | What it adds |
|---|---|---|
| 0.7.0 | `feat/0.7.0-message` | **Message**: encrypted messages between your own devices and trusted friends, with replies, files and search; voice notes recorded on a phone |
| 0.8.0 | `feat/0.8.0-reach` | **Reach**: your own phone sees how a computer is doing and runs commands you approve there |
| 0.9.0 | `feat/0.9.0-interact` | **Interact**: calls, and showing one window. Reach can also use one window |
| 1.0.0 | `feat/1.0.0-pilot` | **Reach Pilot**: an agent you already use reads windows that are not private; you approve each click, text and command on your phone. In 1.0.0 Bloop has no model of its own. Also a Docker folder for your own relay (`deploy/self-hosted-relay/`) |
| 1.1.0, released with 1.2.0 | `feat/1.1.0-reach` | **Reach rebuilt**: tell a computer what to do from your phone, another computer or right there. Type a command, open a terminal, or ask a free model that runs on that computer (optional, through Ollama) |
| 1.2.0 | `feat/1.2.0-talk-glass` | **Talk and Glass**: chat with groups and voice rooms, showing a window to everybody in a room, using another Windows computer of your own, much faster transfers on uneven networks, **Send with Bloop** in the menu of files |

These have automated checks only. Parts of them were tried on one Windows PC by itself. They have **not been tried** in this version between two real computers, on an iPhone or Android phone, or with a real passkey, microphone, window, agent or notification service. The relay container has never been built. [SPEC.md](SPEC.md) says how each part behaves.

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
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --no-fail-fast
sh scripts/build-web.sh   # the phone app, into web/dist
npm run test:pages        # that build at its real address, /bloop/ included
npm run test:e2e
```

## Package on the target OS

```sh
npm run tauri build -- --bundles dmg       # macOS
npm run tauri build -- --bundles nsis,msi  # Windows
npm run tauri build -- --bundles deb,appimage  # Linux, after scripts/linux-needs.sh
cargo build --release -p transfer-cli     # either OS
```

Installers land under `target/release/bundle/{dmg,nsis,msi,appimage,deb}`. Give a friend the matching OS and CPU build of `target/release/bloop` or `bloop.exe`. These local builds do not require updater keys. Distribution signing and notarization are separate release steps.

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
- **Connect a phone** shows a QR code for the phone web app and a one-time pairing code. A phone you connect this way shows a phone icon under **Send to**; Devices has a switch for any other device. The QR code holds only the address of the phone app, `https://subasio-api.github.io/bloop/`; the code is typed by hand and never put in an address. `BLOOP_WEB_ORIGIN` at build time names another one, as `https://host[:port]` with or without a folder. The address is permanent: browser storage, including the phone's identity, belongs to it, so changing it disconnects every paired phone. Storage belongs to the whole host, not the folder, so any other page published at `subasio-api.github.io` could read the phone's identity. Bloop names everything it stores `bloop`, so projects do not overwrite each other, but publish only pages you trust there. The web build (`web/vite.config.ts`) stops on a malformed address, and also on a missing one when `BLOOP_RELEASE=1`.
- Desktop and CLI use iroh's authenticated QUIC transport, including on relays. Normal mode uses n0 discovery and relays. Offline mode uses direct IP addresses and local mDNS. Direct IP paths are labeled Direct, not assumed to be on the same LAN. The connection badge opens diagnostics for the relay and local discovery. Saved devices are checked using an authenticated handshake, independently of mDNS. If a saved address stops answering, Bloop looks up a fresh one within seconds, and asks the public relays directly on networks that filter the lookup service. An access point can block local discovery or direct traffic. Connect with a code in automatic mode when that happens.
- **The phone bridge uses unencrypted HTTP.** Use a trusted private Wi-Fi network or hotspot. Anyone who obtains the URL can upload and download staged files until you choose Stop sharing, quit Bloop or reach 12 hours. Hiding the window leaves the session active. Stage individual files for downloads. Leave the selection empty for uploads only. The browser cannot bypass Wi-Fi client isolation. Choose the hotspot/Wi-Fi interface in Phone without internet when the computer has several adapters.
- Trusted devices are matched by full public key. Verify both devices before enabling automatic acceptance. Compare all four groups of the 16-character safety ID independently on both screens. Names are unverified. State resides under `~/Library/Application Support/Bloop` or `%LOCALAPPDATA%\Bloop`. Protect this directory. It holds the identity, settings, clipboard exports, pending job credentials and checkpoints.
- Keep the files you send unchanged until completion. Bloop checks each one as it is sent, and first reads them all when the other device runs 0.4.2. Incoming files use adjacent `.part` files and are published individually after verification. Existing files are never replaced: a different file with the same name is saved beside it as `name (2)`. One file that cannot be sent or saved does not stop the others; Bloop lists it and Retry sends only what is missing. A lost connection resumes by itself. Cancel is final and removes unfinished files, while files that already arrived stay. Symlinks, special files and reserved `.part` names are skipped and listed. Files arrive in `Downloads/Bloop` unless you choose another folder, and a transfer that cannot fit on the disk is refused before it starts. A request lists every file and points out programs. A device you have not saved can have one open request at a time; Block it, or turn on **Only saved devices can send to me** in Settings. History is kept on this computer only, and Settings can turn that off. Bloop asks before quitting during a transfer and keeps the computer awake while files are moving. Received files, including phone uploads, are marked like browser downloads so macOS or Windows checks them before they first run.

## OS shortcuts

The menu of files and folders has **Send with Bloop**: in Explorer on Windows (on Windows 11 under **Show more options**), and in Finder on a Mac under **Quick Actions**. Any number can be chosen at once. Bloop puts the entry there itself, for this person only, and takes it away when it is removed or when it is turned off in Settings. Windows 11 keeps the short first menu for apps from the Store or with a paid certificate.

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

Ethernet, Thunderbolt networking, USB network adapters and OS-provided Bluetooth PAN can carry QUIC when configured as reachable IP networks. Bloop does not implement hardware-level Bluetooth discovery, Wi-Fi Direct or Apple Wireless Direct Link (AWDL). Nearby means local IP multicast discovery, not physical proximity. A charging cable or pairing over Bluetooth alone does not establish an IP route. Use Offline only on both computers for a local link. Iroh prefers direct routes and uses biased round-trip time to choose among them. This does not measure bandwidth. QR codes only appear in Connect a phone. Native tickets are private text for Bloop.

The portable x64 Windows ZIP includes Bloop.exe, bloop-cli.exe and WebView2Loader.dll. Extract together before launching.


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
