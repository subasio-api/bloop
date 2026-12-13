# Bloop

Send files, text and chat between your devices. Free, open source and end-to-end encrypted. It runs in any modern browser (installable as a PWA) and as a desktop app. bloop runs no servers of its own and needs no accounts: devices find each other through public Nostr relays, and when no direct path works their sealed traffic crosses a public iroh relay. Relays see only random-looking topics and ciphertext.

## Status

See `PROGRESS.md` for what is done and what is next.

## Run it locally

Needs Node 20+. Rust and wasm-pack are only needed to rebuild `pake/`; the compiled WebAssembly is checked in.

```sh
npm install
npm run dev          # local Nostr relay on :7447, iroh relay on :7449, web app on http://localhost:5173
```

Ctrl+C stops all of them. If one is ever left running, `npm run stop` ends this project's dev servers and frees their ports.

Open two browser windows (or a normal and a private window) on http://localhost:5173, then create a room in one and join from the other.

**On a phone on the same Wi-Fi:** run `npm run dev:phone` and open the `https://<your computer's IP>:5173` address it prints. Accept the self-signed certificate warning once. It needs HTTPS because browsers only allow encryption, storage and service workers on secure pages.

## Checks

```sh
npm test             # unit tests: room codes, crypto, merges, chunking, resume, hash checks
npm run lint         # TypeScript typecheck of all packages
npm run test:quick   # unit tests and chromium browser tests, failures only (about 5 minutes)
npm run test:full    # every suite; `-- <stage>` runs one stage (base, rust-big, chromium-1..3, firefox-1..10, webkit, real-msedge, real-brave, human, human-2, bench)
npm run build        # production PWA build
npm run budget       # fails if initial JS, the room chunk or CSS is over budget, or the first screen takes 1 s or more
npm run bench:record -- browser|budget|idle <exe>|<MiB>   # run a benchmark and append its numbers to BENCHMARKS.md
npm run check:dev    # Ctrl+C and `npm run stop` leave no dev processes behind
npm run clean:temp   # delete bloop-* folders left in the OS temp folder
npm run e2e:human    # real Edge and Brave with default settings, against the real `npm run dev`
npm run bench        # MB/s, CPU and memory for Edge to Brave (direct, relay, and the browser's own ceiling)
npm run e2e          # Playwright: 2- and 3-device rooms, wrong code, 50 MB transfer, resume, merge, chat
npm run pake         # rebuild the SPAKE2 WebAssembly (needs Rust + wasm-pack)
cd pake && cargo test
cargo test --manifest-path net/Cargo.toml                 # connectivity, pairing, transfers, Tor, home relay
cargo test --manifest-path filelayer/Cargo.toml           # sealed chunks and manifests
cargo test --manifest-path desktop/src-tauri/Cargo.toml --lib   # the desktop app's offer, accept and contact commands
```

## How the security works

- **Room code `tiger-42-moon`.** The two words never leave the devices. A room's link also carries a 128-bit secret; both stay after `#` (`/r/42#tiger-moon.<secret>`), which browsers don't send to servers. Nostr relays see only a topic and a key derived from the secret (or the whole code), never the code itself.
- **PAKE (SPAKE2).** Each pair of devices runs a SPAKE2 exchange keyed by the room's code, so a wrong code produces a different key. Everything after that (WebRTC offers, answers and ICE candidates) is encrypted with AES-GCM under that key. Nobody running a relay can swap in their own DTLS certificate without knowing the code, and each guess costs one live attempt. After 3 wrong codes the room gets new spoken words (links keep working).
- **Safety emojis.** Four emojis derived from BLAKE3(PAKE key ‖ both DTLS certificate fingerprints). If they match on both screens, you're connected to the right device over the exact connection you see.
- **Device keys.** Each browser makes an Ed25519 key once and signs the session with it, so renames and merges stay tied to the right devices. They're stored only on your device.
- **Transfers.** WebRTC data channels (DTLS-encrypted, including through a relay). Chunks of up to 256 KB with flow control, encrypted and decrypted in background workers. Files are written to the browser's private file storage (OPFS) and checked with BLAKE3 before "Save" appears. Interrupted transfers resume from the last byte stored.
- **Pair offline (no server).** On the home screen, "Pair offline" connects two devices on the same Wi-Fi with no internet. They trade three QR codes (or paste the text): the first device shows its PAKE message, the second answers with its PAKE message and an offer, the first replies with the answer. The offer and answer are shrunk to what a data-channel connection needs, deflated, then encrypted under the PAKE key, so pairing still needs the code words. Local network addresses only (no STUN or relay). The app shell is cached by the service worker, so it loads offline once it has been opened once.
- **App to app.** Two desktop apps send files over iroh (QUIC with post-quantum TLS) in sealed chunks from the file layer, falling back to the browser path. People you add are contacts, paired with a short code and a safety check; each connection proves the contact's identity again. Contacts find each other through sealed records on public Nostr relays (and the DHT and the local network). An Untrusted contact only ever reaches a Tor onion service that lists them, never this device's IP address. A Capsule (`.beam` file) carries files for one contact, opened by double-clicking it. The optional home relay (off by default) serves only your Trusted contacts, and apps pin its certificate.
- **Nothing on servers.** There are no servers of bloop's own. The devices keep the room themselves (the host lets people in); public Nostr relays carry its sealed messages, which expire, and public iroh relays carry sealed frames only while a session needs them.

## Layout

| Folder    | What                                                                          |
| --------- | ----------------------------------------------------------------------------- |
| `web/`    | React + TypeScript + Vite PWA                                                 |
| `shared/` | Room codes, word list and signaling protocol                                  |
| `desktop/`| Tauri desktop app                                                             |
| `net/`    | Rust connectivity (iroh, Tor, pairing, transfers) used by the desktop app     |
| `filelayer/` | Rust file layer (sealed chunks, manifests), also built to WebAssembly for browsers |
| `pake/`   | Rust SPAKE2 (the `spake2` crate) compiled to WebAssembly                      |
| `e2e/`    | Playwright tests                                                              |

## Windows desktop app

`desktop/` wraps the web app with Tauri 2 (native save dialog, transfer-finished notifications, no service worker), and adds app-to-app transfers through `net/`, the tray (close to tray, launch at login), Nearby, contacts, Capsules and the home relay. Hidden in the tray it idles at about 0.05% CPU and 140 MiB (see `BENCHMARKS.md`).

Build (needs Rust and the MSVC build tools; WiX and NSIS are downloaded automatically):

```
npm run desktop:build
```

Installers appear in `desktop/src-tauri/target/release/bundle/` (or under `$CARGO_TARGET_DIR/release/bundle/` if that is set; about 9.7 MiB for the setup and 13.1 MiB for the MSI) (`msi/Bloop_0.1.0_x64_en-US.msi` and `nsis/Bloop_0.1.0_x64-setup.exe`). Note that this build overwrites `web/dist` with a no-service-worker build, so run `npm run build` again for the web app.

Install steps:

1. Run the `.msi` (or the `-setup.exe`).
2. The installers are **unsigned**, so Windows SmartScreen shows "Windows protected your PC". Click **More info**, then **Run anyway**.
3. Start Bloop from the Start menu.

Mac and Linux builds can't be made on Windows; follow-up: build on each OS with the same command.

## Android APK (not built yet)

Not built overnight: no JDK was found on the PATH and the Android SDK could not be confirmed, and nothing was installed. To set it up:

1. Install a JDK 17 and set `JAVA_HOME`.
2. Install Android Studio, then in SDK Manager add the Android SDK Platform, Platform-Tools, Build-Tools and **NDK (Side by side)**.
3. Set `ANDROID_HOME` (usually `%LOCALAPPDATA%\Android\Sdk`) and `NDK_HOME` (`%ANDROID_HOME%\ndk\<version>`).
4. Add the Rust targets: `rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android`.
5. From `desktop/`: `npx tauri android init`, then `npx tauri android build --debug`. The debug APK lands under `desktop/src-tauri/gen/android/app/build/outputs/apk/`.

## Publishing

Desktop installers are built by the GitHub release workflow; the web app is the static files in `web/dist`, for any static host. See `RELEASING.md`.

## License

MIT
