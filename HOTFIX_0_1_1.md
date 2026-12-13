# Bloop v0.1.1 Hotfix: audit and plan

Branch `hotfix-0.1.1`. Items H1–H6 are queued in `PROGRESS.md`. Owner directives win over older repo plans.
Guardrails: never touch `tauri.conf.json` updater keys, signing or the `subasio-api/bloop` release coordinates. No Cloudflare Workers, WebTorrent trackers, PBKDF2 or central accounts. Scoped tests per item; `npm run test:full` only in H6.

Status words: **verified** = read in code; **hypothesis** = reproduce with a test before fixing.

## Phase A findings

### 1. Browser relay: 133 KB/s and "damaged on the way" (H1)
Path: `RelayChannel` (`web/src/lib/relayChannel.ts`, 252 KB frames, AES-GCM) → `FrameRoutes` → `IrohRelays` (`transport/iroh/irohRelays.ts`) → `ReliableStream` (`transport/iroh/reliable.ts`) → `RelayClient` WebSocket (`relayClient.ts`).
- **Verified, crawl:** `ReliableStream` is go-back-N with a fixed `window: 64` packets of about 64 KB (about 4 MB in flight). The receiver only accepts `seq === expected` and discards everything after a gap. One drop (the relay drops when the receiver's queue is full) forces a resend of the whole window at the next RTO. The RTO is `rtoMs: 1500`, doubles per timeout, and caps at 10 s. A lossy relay therefore spends most of its time idle and resending duplicates, which matches about 133 KB/s.
- **Verified, no pacing:** `bufferedAmount` is only `sealing + stream.backlog + ws.bufferedAmount`. `sender.ts:215` waits only above `HIGH_WATER`, and the stream sends the whole window at once. Nothing adapts to loss.
- **Verified, single lane:** one `ReliableStream` per peer (`irohRelays.ts` `Remote`), so no parallelism and no per-lane RTT estimate.
- **Hypotheses, corruption** (`receiver.ts:235`, `inc.push` returns `bad`):
  - `IrohRelays.meet()` calls `forget()` and builds a new `ReliableStream` with a new stream id. If a card is re-sent mid-transfer, the receiver resets `parts` and `expected` at seq 0 and silently drops a half-assembled message, so a chunk goes missing or arrives out of order.
  - `ReliableStream.receive` stores `d.subarray(...)` views of the datagram buffers. Verify that `relayProto.ts` never reuses the buffer.
  - `onAck` ignores any ACK that is not newer than `base`, and `resend()` rewinds `next` to `base`. A route change during resume (`REROUTED` in `sender.ts`) can interleave old and new attempts.
  - Write a lossy/reordering/duplicating relay harness first (`reliable.test.ts` already exists) and reproduce.
- **Fix design:**
  - `ReliableStream` becomes SACK: ACK carries cumulative `next` plus a 32-bit bitmap or ranges. The receiver buffers out-of-order packets and the sender retransmits only holes.
  - Adaptive window: AIMD with an RTT estimate (SRTT/RTTVAR) replaces the fixed RTO. Pace on `ws.bufferedAmount`.
  - Lanes: 2–4 `ReliableStream` lanes per peer for payloads over 1 MB, striped per frame, reassembled by lane+seq with a total frame index so order is explicit end to end.
  - Compression: `CompressionStream('deflate-raw')` before sealing for compressible MIME types only. Skip jpeg, png, webp, mp4, zip, gz, 7z, pdf and similar, and sniff the first chunk. Mark it in the offer so older peers refuse cleanly.
  - ICE upgrade: retry the WebRTC direct link in the background with backoff while on the relay, and move over with the existing `epoch`/`REROUTED` resume.
  - Keep files under 300 lines: split `reliable.ts` into `sack.ts` (ranges/bitmap), `window.ts` (RTT/AIMD) and `reliable.ts`.
- **Gates:** unit tests for loss, reorder, duplicate and RTO; `iroh-relay` and `transfer` Playwright specs 5/5 with zero corruption; before/after MB/s through `record-bench.mjs`.

### 2. Native desktop `net/` (H1)
- **Verified, congestion control and windows:** no `TransportConfig` appears in `net/src/endpoint.rs`, `tls.rs` or `reach.rs`. iroh 1.6 runs on `noq`, not `quinn`, with its default congestion controller and default flow windows. These are the limits on long, high-bandwidth paths. The directive's "Quinn" means noq here: check at implementation whether noq exposes a BBR controller and window setters through iroh's endpoint builder (`transport_config`). If it exposes no BBR, record the exact evidence and take the largest stream and connection windows plus the existing striping.
- **Verified, striping already exists:** `net/src/transfer.rs` uses up to `MAX_LANES` connections, one stream each, parts spread over free lanes. H1 therefore tunes the lane count and measures it. It does not add striping.
- **Verified, disk:** `receive.rs:257` runs `sync_all()` once per file, after its last part. `part_sink.rs:61` syncs on pause only. No per-chunk fsync was found. Treat that claim as unconfirmed until `npm run bench:native` shows a stall. Reading, sealing and writing already run on blocking threads a few frames ahead. Remaining work is deeper read-ahead and write-behind, and `sync_data()` in place of `sync_all()` where metadata is not needed.
- **Gates:** `cargo test --manifest-path net/Cargo.toml`; `npm run bench:native` before and after via `record-bench.mjs`.

### 3. Presence record and 1-on-1 knock (H2)
- **Verified, knock already exists:** `net/src/record.rs` has `knock: Option<u64>` (tag `KNOCK = 1`, after the onion address) inside the fixed `PLAIN_LEN = 860` plain record (860 + 28 bytes nonce/tag = 888 sealed). `knocking()` and `presence()` exist. `web/src/lib/rendezvous.ts` mirrors it (`knock?: number`, `PLAIN_LEN = 860`, `SEALED_LEN`). It was added in item 27 and sizes are fixed, so there is no metadata leak.
- **So H2 does not add a flag.** It wires the existing knock into the UI: an "Incoming" indicator on the 1-on-1 and People rows, a desktop tray notification, and queued/offline sends that set the knock. It also adds tests that sealed length stays 888 with and without knock, in both Rust and TS.

### 4. QR origin, persistence, bundles (H2)
- **Verified:** `platform/page.ts:19` `pageOrigin()` returns `location.origin` (or `bloop://` from disk). `ui/Room.tsx:44` builds the link with it, and `mesh.ts:179` sends it as `page`. In the Tauri app the origin is not a public web URL, so QR codes and invite links break there. Add `VITE_PUBLIC_WEB_ORIGIN` (default `https://bloop-ed3.pages.dev`) in `lib/env.ts`; `pageOrigin()` returns it for desktop and disk pages. Check CSP and the single-file build.
- **Rooms:** no persisted room list. `Room` takes `code` and `create` per mount. Contacts and 1-on-1 codes are in `lib/contacts.ts`/`lib/oneOnOne.ts`. A `rooms` store in IndexedDB (`prefs.ts`/storage worker pattern) must keep the active `mesh` and its transfers alive on switch (today the mesh is tied to the Room screen).
- **Multi-file drop:** files are offered one by one by `sender.ts` (`Job`/`outbox`). A bundle needs a `bundleId` and count on each offer, a grouped inbox card and `Accept all`/`Decline`/`Always accept`. `autoAccept` is separate from the privacy tier.
- **Smart parser:** a new `lib/connectCode.ts` classifies room codes (`shared/src/` room codes), pair codes (`lib/pairing/`, `net/src/pair_code.rs`), and `https://…pages.dev/#/r/…` links. Reuse existing parsers.

### 5. UI slop and mobile (H3, H4)
- **Remove (verified to exist):** `ui/people/DoorCrowd.tsx` (123 lines), `ui/people/PersonDesk.tsx`, `YouDesk.tsx`, `useDeskDrag.ts`, `useRoomSize.ts`, all of `ui/decor/` (Furniture, Stickers, Editor, Layer, art), `ui/room/Strand.tsx` (rewrite, do not delete), `ui/room/Bloom.tsx`, and the header blob art in `Header.tsx`/`Room.tsx`. Grep shows about 99 "desk"/"server"/"everyone in the room"/"Nobody to send" strings across 37 files in `web/src/ui`. Also check `lib/decor*` and the room decor messages in `web/src/room/`, and drop the matching tests and e2e specs.
- **Screens to unify:** `Home.tsx`, `MyPeople.tsx`/`People.tsx`, `pair/Pair.tsx`, `Offline.tsx`, `Join.tsx`, `Room.tsx`, plus `nearby/`. The shell is in `App.tsx` and `nav.ts`.
- **Composer:** `SendBox.tsx`, `OfferButtons.tsx` and `privacy/*Tool.tsx` (Cover, Link, PrivateCopy, SmallerCopy) hold the unlabeled icons; they become staging-bar pills.
- **Contradictory copy:** `OneOnOne.tsx` itself is clean. The "Nobody to send to yet" text lives in the Room/People components used by the 1-on-1 (`room/OneOnOneWaiting.tsx`, `RoomParts.tsx`, `People.tsx`). Fix there.
- **Mobile 390x844:** `OfferButtons.tsx` (49 lines), the transfer list, and `Onboarding.tsx` (safe-area). Add the Playwright bounding-box overlap test.
- **Icons:** `desktop/src-tauri/icons/` has `icon.ico`, `icon.icns`, `icon.png`, sized PNGs, `StoreLogo.png`, `source.png`, and `android/` and `ios/` sets. `web/public/` has `icon.svg`, `icon-192.png` and `icon-512.png`; there is no `favicon.svg` or `apple-touch-icon` yet (add them). One master `b` SVG must feed all of them through a script in `scripts/`. Do not touch `tauri.conf.json` keys when regenerating; only the icon files change.

### 6. Nearby AP and LAN Boost (H5)
- **Verified:** `desktop/src-tauri/src/native/nearby/` (`wifi_direct.rs`, `wlan.rs`, `station.rs`, `session.rs`, `credentials.rs`) starts the access point and an iroh endpoint with a QUIC join code. It serves no HTTP. LAN Boost needs a new small HTTP server (`boost/` module) bound only to the AP interface address (plus an optional probe on the LAN), serving an embedded micro-app and chunk endpoints.
- **Browser constraints:** an `https` page (pages.dev) cannot fetch `http://<ap-ip>` (mixed content), so the micro-app must be served by the AP itself. `http://<ap-ip>` is not a secure context, so `crypto.subtle` is undefined; use `crypto.getRandomValues()` with WASM only. `web/src/pake/` (SPAKE2) and `web/src/filelayer/` (XChaCha20-Poly1305) are WASM and fit. The `#secret` stays in the URL fragment and is never sent to the server. iOS asks the Local Network permission on first use. Whether Safari can join a Wi-Fi Direct group is unproven, so the doc treats the AP as a Windows hosted-network/hotspot SSID and records the hand-test result in `TESTING.md`.
- **Gates:** Rust tests for bind scope and auth; TS tests that run with `crypto.subtle = undefined`; loopback MB/s through `record-bench.mjs`; eduroam→iPhone steps in `TESTING.md`.

## Acceptance gates per item
H1: unit + `iroh-relay` + `transfer` specs 5/5, `cargo test` for `net/`, bench rows recorded. H2: Rust and TS unit tests, scoped e2e (room switch, knock, offline outbox, parser, 4-file bundle, QR URL). H3: scoped e2e (4-file drop card, 2-tap send with no room, 390x844 zero overlap and at least 45% height for files) and `npm test`. H4: `npm run contrast`, `npm run shots`, desktop build packages the new icon. H5: as above. H6: `npm run lint`, `npm test`, `npm run budget`, `npm run contrast`, desktop release build, `npm run test:full` stage by stage.

## Post-0.1.1 Roadmap (v0.2, out of scope for 0.1.1)
- Wired Turbo Pipe: TCP with `sendfile`/zero-copy over Thunderbolt or 10GbE, 1–2.5+ GB/s.
- FastCDC content-defined chunking for delta sync of changed files.
