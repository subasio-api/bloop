# Bloop

Send files, text and chat between your devices. Free, open source and end-to-end encrypted. The web app is the product: it runs in any modern browser and installs to the home screen or dock as a PWA. Servers only introduce devices to each other; files and messages go directly between devices.

## Status

Web MVP (phases 0–3): rooms, verified encrypted connections, text and file sending with resume, people cards with rename and merge, and room chat. **Not built yet:** TURN relay setup and deploy (needs your Cloudflare account), the Tauri desktop app, Android APK, Bluetooth, and offline QR pairing.

## Run it locally

Needs Node 20+. Rust and wasm-pack are only needed to rebuild `pake/`; the compiled WebAssembly is checked in.

```sh
npm install
npm run dev          # signaling on :8787, web app on http://localhost:5173
```

Ctrl+C stops both servers. If one is ever left running, `npm run stop` ends this project's dev servers and frees their ports.

Open two browser windows (or a normal and a private window) on http://localhost:5173, then create a room in one and join from the other.

**On a phone on the same Wi-Fi:** run `npm run dev:phone` and open the `https://<your computer's IP>:5173` address it prints. Accept the self-signed certificate warning once. It needs HTTPS because browsers only allow encryption, storage and service workers on secure pages.

## Checks

```sh
npm test             # unit tests: room codes, crypto, merges, chunking, resume, hash checks
npm run lint         # TypeScript typecheck of all packages
npm run test:quick   # unit tests and chromium browser tests, failures only (about 5 minutes)
npm run test:full    # every suite; `-- <stage>` runs one stage
npm run build        # production PWA build
npm run check:dev    # Ctrl+C and `npm run stop` leave no dev processes behind
npm run clean:temp   # delete bloop-* folders left in the OS temp folder
npm run e2e:human    # real Edge and Brave with default settings, against the real `npm run dev`
npm run bench        # MB/s, CPU and memory for Edge to Brave (direct, relay, and the browser's own ceiling)
npm run e2e          # Playwright: 2- and 3-device rooms, wrong code, 50 MB transfer, resume, merge, chat
npm run pake         # rebuild the SPAKE2 WebAssembly (needs Rust + wasm-pack)
cd pake && cargo test
```

## How the security works

- **Room code `tiger-42-moon`.** The server only ever sees the number (`42`, the "nameplate"). The two words are a password that never leaves the devices. The share link keeps them after `#` (`/r/42#tiger-moon`), which browsers don't send to servers.
- **PAKE (SPAKE2).** Each pair of devices runs a SPAKE2 exchange keyed by the two words, so a wrong code produces a different key. Everything after that (WebRTC offers, answers and ICE candidates) is encrypted with AES-GCM under that key. Even someone running the signaling server can't swap in their own DTLS certificate without knowing the code, and each guess costs one live attempt. After 3 failed joins the room locks.
- **Safety emojis.** Four emojis derived from BLAKE3(PAKE key ‖ both DTLS certificate fingerprints). If they match on both screens, you're connected to the right device over the exact connection you see.
- **Device keys.** Each browser makes an Ed25519 key once and signs the session with it, so renames and merges stay tied to the right devices. They're stored only on your device.
- **Transfers.** WebRTC data channels (DTLS-encrypted, including through a relay). Chunks of up to 256 KB with flow control, encrypted and decrypted in background workers. Files are written to the browser's private file storage (OPFS) and checked with BLAKE3 before "Save" appears. Interrupted transfers resume from the last byte stored.
- **Pair offline (no server).** On the home screen, "Pair offline" connects two devices on the same Wi-Fi with no internet. They trade three QR codes (or paste the text): the first device shows its PAKE message, the second answers with its PAKE message and an offer, the first replies with the answer. The offer and answer are shrunk to what a data-channel connection needs, deflated, then encrypted under the PAKE key, so pairing still needs the code words. Local network addresses only (no STUN or relay). The app shell is cached by the service worker, so it loads offline once it has been opened once.
- **Nothing on servers.** The signaling Durable Object relays opaque messages and forgets the room when the last device leaves or after 30 idle minutes.

## Layout

| Folder    | What                                                                                           |
| --------- | ---------------------------------------------------------------------------------------------- |
| `web/`    | React + TypeScript + Vite PWA                                                                  |
| `signal/` | Cloudflare Worker + Durable Object per room (`partyserver`), plus `/ice` for STUN/TURN servers |
| `shared/` | Room codes, word list and signaling protocol, used by both                                     |
| `pake/`   | Rust SPAKE2 (the `spake2` crate) compiled to WebAssembly                                       |
| `e2e/`    | Playwright tests                                                                               |

## Windows desktop app

`desktop/` wraps the web app with Tauri 2 (native save dialog, transfer-finished notifications, no service worker).

Build (needs Rust and the MSVC build tools; WiX and NSIS are downloaded automatically):

```
npm run desktop:build
```

Installers appear in `desktop/src-tauri/target/release/bundle/` (`msi/Bloop_0.1.0_x64_en-US.msi` and `nsis/Bloop_0.1.0_x64-setup.exe`). Note that this build overwrites `web/dist` with a no-service-worker build, so run `npm run build` again for a web deploy. Set `VITE_SIGNAL_HOST` when building so the app knows which signaling server to use (inside Tauri the page host is not a signaling server).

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

As with the Windows build, set `VITE_SIGNAL_HOST` first.

## Deploying (later)

1. `cd signal && npx wrangler deploy`. Optional relay: `wrangler secret put TURN_KEY_ID` and `TURN_KEY_API_TOKEN` from Cloudflare Realtime TURN. Before going public, tie relay credentials to a live room (see the shortcut note in `signal/src/index.ts`).
2. Build the web app with `VITE_SIGNAL_HOST=<your worker host> npm run build` and deploy `web/dist` to Cloudflare Pages.

## License

MIT
