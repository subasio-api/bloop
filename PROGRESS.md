# Bloop v0.1.1 Hotfix Progress

## Done
- Bloop v0.1.0 baseline complete (Items 1–98, W-align, Cloudflare exit, C-wire, C6, C10-pack, F, B3–B5, L). Full archive: `docs/HISTORY_0_1_0.md`.
- Hotfix audit and plan written: `HOTFIX_0_1_1.md` (read it before starting any item below).

## In progress

## Next

1. [hard] H1-speed: Browser Relay & Native Desktop Speed Breakthrough + Corruption Fix.
   - Browser (`reliable.ts`, `relayClient.ts`, `receiver.ts`, `sender.ts`): replace Go-Back-N with Selective ACK (SACK), adaptive sliding window, and `bufferedAmount` backpressure pacing; fix EOF/reordering corruption race; add 2–4 parallel relay lanes (>1 MB); stream compressible MIME types through `CompressionStream('deflate-raw')` (skip already-compressed formats); add background ICE upgrade retries.
   - Native (`net/`): switch the iroh (noq) transport to BBR congestion control + 16–32 MB flow windows + multi-connection striping (striping already exists via `MAX_LANES`: tune and measure), and decouple disk I/O with double-buffered read-ahead/write-behind + single completion `sync_data()`.
   - Done when: unit tests + `iroh-relay` & `transfer` Playwright specs pass 5/5 with zero corruption, native `net/` tests pass, and before/after browser relay + native file-to-file loopback MB/s are recorded via `record-bench.mjs`.

2. [hard] H2-modular-core: Drop-First Core — Persistent Rooms, Unified People, 1-on-1 Knock, Drop Bundles & `pages.dev` QR.
   - Persist Rooms locally (IndexedDB + desktop sync) as switchable, renameable spaces (`{ roomId, roomSecret, name, pinnedAt }`) without dropping active transfers on switch.
   - Upgrade People store (linked devices pinned + saved contacts + explicit `shielded` vs `direct` privacy tier + separate `autoAccept` flag).
   - 1-on-1 knock: the encrypted knock already exists inside the fixed 888-byte sealed presence record (`net/src/record.rs`, `web/src/lib/rendezvous.ts`). Wire it to an "Incoming" indicator + tray notification for waiting/queued 1-on-1 transfers, and add Rust + TS tests that the sealed length stays 888 with and without knock (zero metadata leak).
   - Add unified smart code/URL parser (auto-detecting room code, pair code, or invite link) and multi-file Drop bundle protocol (`bundleId`, 1-click `Accept all` / `Decline` / `Always accept`).
   - Route all QR codes and invite links to `VITE_PUBLIC_WEB_ORIGIN` (default `https://bloop-ed3.pages.dev`).
   - Done when: Rust + TS unit tests and scoped e2e verify room persistence/switching, 1-on-1 knock & offline outbox, smart code parser, 4-file Drop bundle protocol, and `https://bloop-ed3.pages.dev` QR URLs.

3. H3-workspace-ux: Unified 3-Part Workspace, Contextual Staging Bar, Drop Cards, Security Clarity & Mobile 390x844 Fix.
   - Remove playroom/rug/desks/DoorCrowd, curved gradient header blobs, floating title circles, and all "someone's desk" / "bloop's server" / "everyone in the room" (in 1-on-1) copy.
   - Build 3-part shell (collapsible left rail on desktop, 3 bottom tabs on mobile): `Drop`, `People`, `Rooms`, plus unified `+ Connect` modal (smart input + Offline/Same Room + Air-Gap Capsule tabs) and desktop `Ctrl+K`/`Cmd+K` command palette.
   - Global drag-anywhere overlay reaching any target in <=2 taps without creating a room; quiet pulse orb when empty/connecting collapsing into compact peer bar (stagnant strand when idle, gentle directional fiber pulse ONLY while transferring, static under `prefers-reduced-motion`), giving >=70% desktop viewport to files.
   - Replace unlabeled composer icons with a contextual Pre-Send Staging Bar (readable pills shown only when relevant: Strip EXIF/GPS, Redact/Crop, Smaller copy, Add handoff note, Queue for offline peer / Export .beam Capsule) and fix the 1-on-1 "Nobody to send to yet" contradiction.
   - Overhaul file list into Pending / Active / Completed with grouped Drop cards (`Accept all`, expandable files, unified progress + live MB/s + ETA, auto-folder save on desktop, expandable route + BLAKE3 receipt), one top-bar Posture pill (`Standard E2E` / `Strict Tor-Only` / `Air-Gap`), and clear `Shielded` vs `Direct-Allowed` contact indicators.
   - Fix all mobile bugs (`env(safe-area-inset-top)` onboarding overlap, single `E2E` badge, stacked non-overlapping card actions) and add a Playwright `390x844` test asserting zero bounding-box overlap and >=45% viewport height for files.
   - Done when: scoped e2e (incl. 4-file Drop card, 2-tap non-room send, and `390x844` zero-overlap gate) and `npm test` pass.

4. H4-brand-system: Unified Geometric `b` App Icon + Refined Fiber Wordmark + Calm Semantic Palette.
   - Create one master SVG for the crisp geometric lowercase `b` app icon (deep ink tile + subtle fiber prism edge, crisp at 16px, zero AI slop) and regenerate ALL web (`favicon.svg`, `apple-touch-icon`, PWA) and desktop (`desktop/src-tauri/icons/` `.ico`, `.icns`, `.png`, tray) icons from it.
   - Refine the `bloop` fiber-optic wordmark (~45% slower smooth flow, GPU-only transform/opacity, paused on tab blur, static under `prefers-reduced-motion`).
   - Unify button/badge tokens into one calm high-contrast palette (eliminating neon-green walls and clashing cyan/pink buttons).
   - Done when: all desktop & web icon assets derive from the single master SVG, `npm run contrast` passes, `npm run shots` regenerates clean desktop/mobile screenshots, and desktop build packages the new icon cleanly.

5. [hard] H5-eduroam-boost: Browser-Safe Local Wi-Fi Direct LAN Boost (iOS Safari Compatible).
   - Extend desktop `nearby_start` to serve a minimal embedded LAN Boost micro-app at `http://<ap-ip>:<port>/#<128-bit-secret>` strictly bound to the Wi-Fi Direct AP interface (plus quick LAN probe on non-isolated Wi-Fi).
   - SAFARI CONSTRAINT: ZERO `crypto.subtle` and ZERO self-signed HTTPS certs. Authenticate `#secret` via pure-JS/WASM HKDF/SPAKE2 + `crypto.getRandomValues()` and seal streams with `bloop-file-layer` WASM (XChaCha20-Poly1305) over parallel HTTP chunked streams.
   - Replace the dead-end "Slow route / Nearby is faster" tooltip with an actionable "Boost speed" button showing the 2-step Wi-Fi QR + LAN Boost link.
   - Done when: Rust + TS tests (including `crypto.subtle = undefined` non-secure context test) and desktop build pass, loopback LAN Boost MB/s is recorded via `record-bench.mjs`, and eduroam->iPhone hand-test steps are logged in `TESTING.md`.

6. H6-verify: Full Hotfix Verification Gate (v0.1.1).
   - Run `npm run lint`, `npm test`, `npm run budget`, `npm run contrast`, desktop release build (do NOT touch updater/signing config), and `npm run test:full`.
   - Fix any regressions, update `BENCHMARKS.md` and `MORNING.md`, write `ALL WORK COMPLETE` at the top of `PROGRESS.md`, and commit.
