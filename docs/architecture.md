# Architecture

How the code is laid out today, and why each dependency is there. Where it is heading: `connectivity.md`.

## Module map

```
web/src/main.tsx → ui/            screens; reads store.ts, calls the room session
                      │
                   mesh.ts        one room session; ties the parts together
         ┌────────────┼────────────┬─────────┐
     transport/    transfer/     room/     lib/gameCtl.ts
         └────────────┴─────┬──────┴─────────┘
                 store.ts, prefs.ts, lib/, platform/

shared/  ← used by web/ and by signal/ (Cloudflare Worker)
desktop/ = the built web/ in a Tauri window
```

| Part                           | Job                                                                                                                                                                                                          |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `web/src/ui/`                  | Screens and dialogs. `room/` header, alerts, tabs; `people/` desks, drag, menus; `settings/`; `games/`; `decor/`; `pair/` the Add a person screen (`/pair`, lazy); `nearby/` the Nearby screen (`/nearby`, lazy, app only): make a network and show its QR code, or scan one and join, then send over the link                                     |
| `web/src/lib/pairing/`         | Pairing, a byte-for-byte port of `net/` (`code.ts`, `exchange.ts`, `safety.ts`; fixtures in `net/tests/fixtures/` check both ways), the session over a mailbox (`session.ts`) and the sealed name (`hello.ts`). Contacts live in `lib/contacts.ts` (their own IndexedDB): paired, saved from a room's desk menu (`room/remember.ts`, with a pairwise secret from both identity keys, `lib/contactKey.ts`) or your own linked devices (saved when linking finishes); listed on the My people screen (`ui/MyPeople.tsx`), with Open now or Offline from presence: `lib/rendezvous.ts` (the web port of `net/src/rendezvous.rs`, checked by `net/tests/rendezvous_web.rs`) seals an "I am here" record under a daily key only the contact can derive, `transport/nostr/rendezvousEvent.ts` makes it a Nostr event, `transport/presence.ts` publishes and watches through the public Nostr relays (loaded after the first screen), `transport/presenceStatus.ts` holds what the screens read; a 1-on-1 with a contact (`ui/OneOnOne.tsx`, route `/with`, the key only in history state) is an ordinary room whose code both sides make from their shared secret (`lib/oneOnOne.ts`): the lower key makes it, the other joins and waits with no "no such room" (`wait` in the room query), and the door lets in only that contact (`Door.only`) |
| `web/src/mesh.ts`              | The room session: `door`, `sender`, `receiver`, `messages`, `games`. The parts reach it only through typed interfaces (`PeerHost`, `ServerMsgHost`, the objects built in `Mesh`)                             |
| `web/src/transport/`           | Signaling socket (the Worker and public Nostr relays in `nostr/`: topic (BLAKE3) and key (HKDF) from the room's 128-bit secret that links carry, the room kept by the devices in `nostr/room.ts`, its host enforcing the Worker's rules with `keeper.ts`, `hostRules.ts` and `hostMemory.ts` (three wrong codes change the spoken words, never lock); someone with only the spoken code asks the host for the secret in the lobby, `nostr/lobby.ts`; both run together, merged into one room by `signalMix.ts` and `mixSocket.ts`; production builds use the public hosts in `lib/publicSignal.ts`, which the CSP names), one `Peer` per device and the `Roster`, handshake (PAKE before SDP, then each device's sealed iroh relay card), keys, relay and direct routes (relay frames go through the Worker while it shows the device, else through an iroh relay: `frameRoutes.ts`; the iroh relay protocol spoken over a browser WebSocket without iroh, with ordered, acknowledged delivery over its datagrams, in `iroh/`), the door, reload seat, offline pairing, the pairing mailbox (`pairMailbox.ts`, a Worker room per pairing topic until Nostr signaling), connection log |
| `web/src/transfer/`            | Sending, send queue, the offline outbox (`outbox.ts`: files waiting for someone who isn't here, kept across reloads; `outboxFlush.ts` sends them when that person's device is ready), receiving (who is asked before a file comes in: `acceptRule.ts`), resume, the encryption worker. What is sent is a `File` or, in the desktop app, a picked path (`outgoing.ts`); app to app, the offer carries an iroh ticket the receiving app fetches with, falling back to the old way on any failure (`iroh.ts`, `irohReceive.ts`) |
| `web/src/room/`                | Chat and texts, linking and decor messages, alerts, changed-key check                                                                                                                                        |
| `web/src/lib/`                 | Everything smaller, mostly pure logic: crypto and identity; file chunking and the storage worker; people, desks, furniture and games; sound, notifications, updates, theme, CSP                              |
| `web/src/platform/`            | The only place that asks which browser or system this is: device, WebRTC, audio, notifications, saving, desktop (Tauri: `desktop.ts`, picked paths `nativeFiles.ts`, the app's own transfers `nativeTransfer.ts`, the Nearby link's commands and events `nearby.ts`), storage backends (OPFS, database, memory), where the page lives (`page.ts`: a page opened from disk keeps its route in the hash). Imports nothing from the rest of the app |
| `web/src/store.ts`, `prefs.ts` | App state (zustand); what is kept on the device                                                                                                                                                              |
| `web/src/selftest/`, `pake/`   | Settings > Connection test; the built SPAKE2 WebAssembly                                                                                                                                                     |
| `signal/src/`                  | The Worker: one Durable Object per room that admits, locks, passes signaling and relays ciphertext (`admit.ts`, `lock.ts`, `ice.ts`)                                                                         |
| `shared/src/`                  | Room codes, word list, signaling message types                                                                                                                                                               |
| `desktop/src-tauri/`           | Rust: starts Tauri and its plugins; links `net/`. `src/native/`: the commands that offer, withdraw and accept transfers between two apps (`commands.rs`), only for paths the person picked through Rust's picker or dropped (`picked.rs`), with progress events of counts and states only (`event.rs`), and reading a picked file piece by piece for the old path (`read.rs`); a receive can be paused, resumed and cancelled (`receiving.rs`); the Nearby network: a Windows Wi-Fi Direct access point with a one-time name and password, off until started (`nearby/`), and the Nearby session on top of it: host or join by code, pair over the link, offers over it, and the joining side's old Wi-Fi network rejoined afterwards (`nearby/session.rs`, `station.rs`, Windows WLAN profiles in `wlan.rs`); the endpoint starts on first use |
| `pake/`                        | Rust source of SPAKE2                                                                                                                                                                                        |
| `filelayer/`                   | Rust: the file layer, pure and with no I/O: sealed 1 MiB chunks (`chunks.rs`, `chunk_progress.rs`, `file_key.rs`, `file_error.rs`) and the encrypted manifest (`manifest.rs`, `manifest_entry.rs`). `net/` uses it and re-exports it; `filelayer/wasm/` builds the same code for browsers (`npm run filelayer` into `web/src/filelayer/pkg/`, loaded on first use by `web/src/transfer/fileLayer.ts`). Shared test vectors in `filelayer/tests/fixtures/` (`file_rust.txt` sealed by Rust, `file_web.txt` by the WebAssembly), each checked on both sides |
| `net/`                         | Rust: account-free connectivity (`docs/connectivity.md`). Now: iroh endpoints with post-quantum TLS, no n0 DNS and explicit relays (`endpoint.rs`, `tls.rs`); identity key in the OS key store with a file fallback, daily endpoint key (`identity.rs`, `vault.rs`, `keystore.rs`); pairing by short code or QR (`pairing.rs`, `pair_code.rs`, which reads `shared/src/words.ts`), the 6-digit safety number (`safety.rs`) and a signed fresh challenge on every connection (`auth.rs`); rendezvous slots, a key pair and seal key per day and direction from the pair secret, and the fixed-size sealed record whose contents follow the contact's trust (`rendezvous.rs`, `record.rs`), published and found by an iroh address lookup (`lookup.rs`, reading side `lookup/find.rs`; Untrusted contacts' records name a second, shielded endpoint with Tor as its only transport and its own onion service, and the racer reaches them over Nearby and Tor only: `shield.rs`) on every board (`board.rs`): the Mainline DHT, and Nostr relays over TCP as short-lived signed events (`nostr.rs`, `nostr_relays.rs`), with the contacts' secrets and trust in `contact_book.rs`; Trusted contacts announced and found on the local network over mDNS (`local.rs`); the file layer (`filelayer/`, above) on disk (`file_source.rs`, `file_sink.rs`, `placement.rs`, `safe_name.rs`), files cut into 16 MiB parts, each sealed and checked on its own (`part.rs`, `part_sink.rs`), a whole transfer handed out part by part (`outgoing.rs`, `incoming.rs`) over one stream on each of up to 16 connections to the contact (`transfer.rs` wire format, `send.rs`, `receive.rs`); offers: picked paths listed (`listing.rs`), served only to a connection with the offer's one-time token (`outbox.rs`), which the receiver presents once accepted (`fetch.rs`, `ticket.rs`), with byte counts for progress (`meter.rs`); a fetch pauses keeping its partial files and resumes by telling the sender which parts and full chunks it has (`resume.rs`), and either side can cancel, leaving no partial file; the path racer, pure logic with no sockets or clock, that starts every allowed route (Tor only after a few seconds without a direct path), keeps the transfer on the best one up and retries failed ones with a doubling backoff, and says to offer a Capsule once nothing has been up for a minute (`racer.rs`; connecting or giving up for a Capsule, Tor closed again: `reach.rs`); the Capsule itself, one `.beam` file for a paired contact: an outer layer of equal-size records sealed under a key from the pair secret, a random salt and both identities, with nothing readable (no magic, names or keys), the reader trying each contact's key (`capsule.rs`, `capsule_error.rs`), and the file layer inside it, part after part (`capsule_files.rs`), and the watch that feeds it one iroh connection's open paths (relay, local network or direct internet) and hands its answers to a hook, which starts Tor when no direct path came in time (`route_watch.rs`); the home relay, off unless turned on: an iroh relay over HTTPS on a TCP port the router is asked to forward, with one self-signed certificate kept in the vault, serving only the admitted endpoints (the owner's and contacts' current ids) (`home_relay.rs`), which contacts trust by its pin while other relays need the Mozilla roots (`relay_trust.rs`); the route watch counts a path through a known home relay as the home relay route, ahead of n0's; Tor inside the app through Arti (`tor.rs`): its own onion service in restricted discovery mode, whose descriptor only contacts holding a listed discovery secret can read (`onion.rs`); Tor as an iroh transport, QUIC packets framed on one onion stream per contact (`tor_transport.rs`), the path ladder as iroh's path selector so Tor carries a connection only while no IP or relay path works (`path_rank.rs`), and connecting with the racer opening Tor when its turn comes, at once in Private mode, where the address keeps only Tor (`tor_route.rs`); reaching Tor where it is blocked: plain first, then a WebTunnel and a Snowflake bridge, plain skipped with "Always hide Tor use", one client moved from way to way, and a dialer that waits while Tor starts (`tor_access.rs`), with the helper programs and bridge lines that set Arti up for each bridge (`bridges.rs`); Nearby: a join code holding the network name, password, one-time secret and the host's local IPv4 addresses (`nearby_code.rs`), and a one-time endpoint on that link only, which pairs with the code's secret and carries offers (`nearby.rs`); Private mode's endpoint has no UDP socket, relay or port mapping (`endpoint.rs`), and its lookup reaches Nostr through Tor's exits only, with no DHT, publishing just the endpoint id and onion address (`lookup.rs`, `nostr_relays.rs`)         |

Rules: outside `ui/`, only `main.tsx` imports from it (and one test). Heavy work (file encryption, hashing, disk writes) runs in
`transfer/cipher.worker.ts` and `lib/storage.worker.ts`.

## Runtime dependencies

"Loads": **first** = in the first screen's JavaScript, **room** = when a room opens, **use** = only when
that feature is used. `npm run budget` holds the sizes.

### Web app (`web/package.json`)

| Package                                  | Why it is here                                                                               | Loads                  |
| ---------------------------------------- | -------------------------------------------------------------------------------------------- | ---------------------- |
| `@bloop/shared`                          | Our own room codes and protocol types                                                        | first                  |
| `react`, `react-dom`                     | The UI                                                                                       | first                  |
| `zustand`                                | App state outside React, so `transport/` and `transfer/` can update it                       | first                  |
| `idb-keyval`                             | Small IndexedDB wrapper: preferences, device identity, chunk storage without OPFS            | first                  |
| `lucide-react`                           | Icons, tree-shaken (the app has no emoji)                                                    | first, then per screen |
| `@fontsource/inter`                      | The font, served by us: no font host, which the CSP would block                              | first (CSS)            |
| `partysocket`                            | Reconnecting WebSocket to the Worker, only in `transport/signalSocket.ts` (leaves with the Worker)                                | room                   |
| `@noble/curves`                          | Ed25519 device identity, the same in every browser (WebCrypto only gained it recently); secp256k1 Schnorr signatures for Nostr signaling events (`transport/nostr/event.ts`, lazy); the iroh relay handshake signature (`transport/iroh/relayProto.ts`) | room, pairing, Nostr signaling, iroh relay |
| `@noble/hashes`                          | BLAKE3 and byte helpers for short, synchronous hashes (keys, safety codes, game commits, the iroh relay challenge); HKDF and SHA-512 for pairing and the safety number | room, pairing          |
| `hash-wasm`                              | Fast streaming BLAKE3 for whole files, in the storage worker                                 | use (transfer)         |
| `comlink`                                | Typed calls into the two workers                                                             | room                   |
| `radix-ui`                               | Accessible dialog, popover and menu (focus trap, keyboard, screen readers)                   | room, or use           |
| `@dnd-kit/core`                          | Dragging desks and devices, with keyboard support                                            | room                   |
| `react-dropzone`                         | Drop and pick files in the send box                                                          | room                   |
| `motion`                                 | Enter, exit and layout animation. Screens that use it load through `ui/lazyAnimated.tsx`     | room, or use           |
| `qrcode`                                 | Draws QR codes (invite, link a device, offline pairing)                                      | room, or use           |
| `qr-scanner`                             | Reads QR codes with the camera; browsers' `BarcodeDetector` is missing in Safari and Firefox | use                    |
| `canvas-confetti`                        | The burst when a transfer finishes                                                           | use                    |
| `@tauri-apps/plugin-dialog`, `-fs`       | Desktop: choose where to save, write the file; read picked paths' sizes (`platform/nativeFiles.ts`) | use (desktop) |
| `@tauri-apps/api`                        | Desktop: the window's drag-and-drop event, which gives file paths, and calling the app's own commands and hearing their events (the file picker, `platform/nativeFiles.ts`; offers, fetches and reads, `platform/nativeTransfer.ts`) | use (desktop)          |
| `@tauri-apps/plugin-notification`        | Desktop notifications                                                                        | use (desktop)          |
| `@tauri-apps/plugin-updater`, `-process` | Desktop: install an update, restart                                                          | use (desktop)          |

The plugins bring in `@tauri-apps/api`. Encryption itself is the browser's WebCrypto (AES-256-GCM, HKDF),
and offline pairing compresses with the built-in `CompressionStream`.

### Worker (`signal/package.json`)

| Package         | Why it is here                           |
| --------------- | ---------------------------------------- |
| `@bloop/shared` | The same protocol types as the web app   |
| `partyserver`   | Rooms and WebSockets on a Durable Object |

`@bloop/shared` has no dependencies of its own.

Test tooling at the root (`package.json` dev dependencies) includes `ws`: the local Nostr relay and
WebSocket tracker the serverless signaling tests talk to (`e2e/nostrRelay.ts`, `e2e/trackerServer.ts`).
It is never in the app.

### SPAKE2 WebAssembly (`pake/Cargo.toml`)

| Crate              | Why it is here                                             |
| ------------------ | ---------------------------------------------------------- |
| `spake2`           | The password-authenticated key exchange from the room code |
| `wasm-bindgen`     | Calls between the WebAssembly and JavaScript               |
| `getrandom` (`js`) | Randomness in the browser for `spake2`                     |

### File layer (`filelayer/Cargo.toml`, `filelayer/wasm/Cargo.toml`)

| Crate | Why it is here |
| ----- | -------------- |
| `aes-gcm` (no default features, `aes`, `alloc`) | Seals chunks on CPUs with AES instructions. Without defaults: they only add nonce helpers through getrandom 0.2 |
| `chacha20poly1305` (no default features, `alloc`) | Seals chunks elsewhere, and always in browsers (WebAssembly has no AES instructions); the same `aead` 0.5 interface as `aes-gcm` |
| `hkdf`, `sha2` | Each file's key from the transfer key |
| `blake3` | Hashes every chunk and the digest in each file's end frame |
| `zeroize` | Wipes derived key bytes |
| `getrandom` | Each frame's random nonce and transfer keys; in browsers through `crypto.getRandomValues` (`wasm_js`, in `wasm/` only) |
| `wasm-bindgen` (`wasm/` only) | Calls between the WebAssembly and JavaScript; the same version as `pake/` |

All were in `net/` before item 68 moved the layer out. The WebAssembly is 156 kB (49 kB gzipped) plus 5 kB gzipped of glue, fetched only when a transfer first asks for it.

### Connectivity (`net/Cargo.toml`)

| Crate                                                       | Why it is here                                                                                                                                                     |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `iroh` (no default features, `portmapper`, `tls-aws-lc-rs`, `unstable-custom-transports`) | QUIC between endpoint keys, relays and hole punching; asks the router to forward the port. Without defaults so iroh's ring stays out (it would win over aws-lc-rs). Custom transports carry the same QUIC connection over Tor (`tor_transport.rs`); the feature is marked unstable and may change in any iroh release |
| `bytes`, `iroh-base`, `noq-udp`, `n0-watcher`               | The types iroh's custom transport interface is written in: packets, the Tor transport's addresses, receive buffers, and the watcher that reports its own addresses (all iroh's own, already in the tree) |
| `rustls` (`aws_lc_rs`, `prefer-post-quantum`)               | The TLS provider handed to iroh, with the hybrid X25519MLKEM768 key exchange first                                                                                 |
| `noq` (no default features)                                 | iroh's QUIC library; only its handshake data type, to read which key exchange a connection used                                                                    |
| `keyring-core`                                              | One interface to the OS key store, which keeps the identity key (`keystore.rs`)                                                                                    |
| `windows-native-keyring-store` (Windows only)               | Windows Credential Manager behind that interface                                                                                                                   |
| `apple-native-keyring-store` (`keychain`, macOS only)       | The macOS Keychain behind it (iOS needs its `protected` store, added with the phone app)                                                                           |
| `zbus-secret-service-keyring-store` (Linux only)            | The Secret Service behind it; async-io runtime so its blocking calls are safe inside iroh's tokio                                                                  |
| `zeroize`                                                   | Wipes key bytes read from a store when they are dropped (already in the tree through iroh)                                                                         |
| `spake2`                                                    | Short-code pairing, the same crate as `pake/` (it brings its own older curve25519, sha2 and hkdf)                                                                  |
| `hkdf`, `sha2`                                              | HKDF-SHA256 for the pair secret, sealing keys, relay topics and per-connection proofs; SHA-512 for the safety number (already in the tree through iroh)             |
| `aes-gcm`                                                   | Seals the identity each side sends while pairing, and rendezvous records (already in the tree through iroh)                                                        |
| `data-encoding`                                             | Base32 for the QR payload, so it fits the QR alphanumeric mode (already in the tree through iroh)                                                                  |
| `getrandom`                                                 | The QR one-time secret, pairing and record nonces, short codes and connection challenges (already in the tree through iroh)                                        |
| `mainline` (no default features, `node`, `async`)           | The BitTorrent Mainline DHT: rendezvous records as signed BEP 44 items (`board.rs`). Used directly, not through pkarr: the record is already sealed, and pkarr brings an HTTP client and its relays. Small: its other crates are mostly already in the tree |
| `n0-future`                                                 | The stream type iroh's address lookups return (already in the tree through iroh)                                                                                   |
| `tokio` (`net`, `rt`, `sync`, `time`)                       | The connection test's UDP and TCP probes (`diagnose.rs`); the task that republishes records every 30 minutes; sending files reads, seals and writes on blocking threads fed through bounded channels, lanes stop together through a `watch` channel, and small writes wait up to 5 ms to fill a packet (`send.rs`, `receive.rs`) (already in the tree through iroh) |
| `tracing`                                                   | Reports a failed republish (already in the tree through iroh)                                                                                                      |
| `k256` (no default features, `schnorr`)                     | Nostr events must be signed with BIP-340 Schnorr over secp256k1 (`nostr.rs`). Pure Rust; new to the tree with its RustCrypto curve crates and `signature` 2       |
| `serde_json`                                                | Nostr events and relay messages are JSON (new to the tree, small; serde was already there)                                                                         |
| `tokio-websockets` (`client`, own connector, `aws_lc_rs`)   | The WebSocket client for Nostr relays (`nostr_relays.rs`), the one iroh's relay client already uses                                                               |
| `tokio-rustls`, `webpki-roots`                              | TLS for `wss://` relays with the post-quantum provider and the standard roots (already in the tree through iroh)                                                   |
| `url`                                                       | Checks relay addresses: `wss://`, or `ws://` only on this machine (already in the tree through iroh)                                                               |
| `futures-util` (`sink`, `alloc`)                            | Sends and receives on the WebSocket; runs the connection test's probes together (already in the tree through iroh)                                                                                             |
| `iroh-mdns-address-lookup`                                  | Finding Trusted contacts on the local network with no internet (`local.rs`); n0's own mDNS lookup. Brings `swarm-discovery`, `hickory-proto` (DNS packets), `acto` and `parking_lot` |
| `bloop-file-layer`                                          | The file layer (`filelayer/`, above), re-exported; Capsule seals its records with its ciphers                                                                      |
| `iroh-relay` (no default features, `server`, `tls-aws-lc-rs`) | The home relay's server (`home_relay.rs`), n0's own. `server` also turns on its `tls-ring` and brings its HTTP server and Let's Encrypt client (unused: the certificate is handed in). Bloop's provider is given by name, so the post-quantum exchange stays. Already in the tree through the tests |
| `rcgen` (no default features, `ring`)                       | Makes the home relay's self-signed certificate; on ring, which the relay server brings (its aws-lc-rs backend would add a crate). Already in the tree through the relay server |
| `portmapper` (no default features)                          | Asks the router to forward the home relay's TCP port (UPnP, PCP, NAT-PMP); n0's, already in the tree through iroh                                                  |
| `arti-client` (no default features; `tokio`, `rustls`, `static-sqlite`, `compression`, `onion-service-client`, `onion-service-service`, `restricted-discovery`, `experimental-api`, `keymgr`, `bridge-client`, `pt-client`) | Tor inside the app (`tor.rs`, `onion.rs`): the Tor Project's Rust client and an onion service only listed contacts can find. Restricted discovery and the client's discovery-key calls are experimental features (owner question in PROGRESS.md). rustls with Bloop's provider installed as the default (no OpenSSL or native TLS); SQLite built in for its directory cache (Windows has none). The largest addition to the tree: 37 `tor-*`/`arti` crates plus SQLite, zstd and xz; `net/Cargo.lock` now lists 760 packages. `bridge-client` and `pt-client` (item 51) reach Tor through a bridge and run the helper programs that disguise it (`bridges.rs`); they add only `tor-ptmgr` (761) |
| `tor-hsservice`, `tor-hscrypto`, `tor-llcrypto`, `tor-cell`, `tor-proto`, `tor-persist`, `tor-rtcompat`, `safelog` (no default features) | Arti's own crates, named only for their types: the service's settings, discovery keys, stream requests and replies, the runtime, and printing an onion address. All come with `arti-client` |

The tests also use tokio's macros and networking, `blake3` to check what arrived, and `tokio-websockets`' server half for the local Nostr relay in `net/tests/common/nostr_relay.rs`, and iroh's `test-utils` with `iroh-relay`'s `test-utils` for the local iroh relay in `net/tests/relay.rs` (tests only: nothing of these ships).

### Desktop app (`desktop/src-tauri/Cargo.toml`)

| Crate                                                                 | Why it is here                                                                                                                              |
| --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `tauri`                                                               | The window around the web app, using the system webview                                                                                     |
| `tauri-plugin-dialog`, `-fs`, `-notification`, `-process`, `-updater` | The Rust side of the plugins above                                                                                                          |
| `bloop-net`                                                           | Our `net/` crate: its TLS provider is installed at startup, for the updater too (the updater also compiles ring in); offers and fetches (`src/native/`) |
| `iroh` (no default features)                                          | The endpoint's relay and port mapping settings in `src/native/` (n0's public relays in the app, none for two apps on loopback); the same crate and features as `bloop-net`'s |
| `serde` (`derive`)                                                    | The offers and events the webview gets (already in the tree through tauri)                                                                  |
| `blake3`                                                              | A picked file's hash for the old path's offer (`src/native/read.rs`), the same hash the webview gives a `File` (already in the tree through `bloop-net`) |
| `serde_json`                                                          | Used by the code Tauri generates for the `plugins` section of `tauri.conf.json`                                                             |
| `tokio` (`sync`)                                                      | The endpoint starts once, on first use, and the picker answers on a channel (`src/native/`); `time` and `macros` for `bluetooth.rs`          |
| `getrandom`                                                           | The Nearby network's one-time name and password (already in the tree)                 |
| `windows` (Windows only; `Devices_WiFiDirect`, `Security_Credentials`, `Foundation`) | The Wi-Fi Direct legacy access point (`nearby/wifi_direct.rs`); already in the tree through tauri |
| `btleplug`, `uuid`, `futures`                                         | Only for `bluetooth.rs`, a scan-only spike the app never calls (`bluetooth.md`). Waiting on the owner's Bluetooth decision in `PROGRESS.md` |

## Build and test tools (not shipped)

Vite with the React, Tailwind, PWA and self-signed HTTPS (`dev:phone`) plugins; TypeScript; ESLint and
Prettier; Vitest; Playwright; wrangler and the Workers types; the Tauri CLI and `tauri-build`;
wasm-pack (installed with cargo, only to rebuild `pake/` and `filelayer/wasm/`); `cargo test` for `net/` and `filelayer/`.
