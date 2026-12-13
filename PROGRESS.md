# Bloop v0.1.1 Hotfix Progress

## Done
- Bloop v0.1.0 baseline complete (Items 1–98, W-align, Cloudflare exit, C-wire, C6, C10-pack, F, B3–B5, L). Full archive: `docs/HISTORY_0_1_0.md`.
- Hotfix audit and plan written: `HOTFIX_0_1_1.md` (read it before starting any item below).
- H1-speed (2026-12-13): relay stream with selective ACKs, RTT timeout, AIMD window and socket pacing (`transport/iroh/sack.ts`, `window.ts`, `reliable.ts`); up to 3 relay lanes (`lanes.ts`); deflate-packed relay chunks for files that may shrink (`lib/deflate.ts`, `z` in hello and offer); strict chunk counters, repeats skipped; direct link retried for the whole session; native `sync_data`. Root cause of "damaged on the way" below. Checks: 652 unit tests, lint, `iroh-relay`/`relay`/`several-files` specs 25/25 (5x each), all `net/` tests incl. `rust-big`, benches in `BENCHMARKS.md` ("H1 before/after").
- H2-modular-core (2026-12-13): `pages.dev` origin for links and QR codes; smart connect parser (`lib/connectCode.ts`); 888-byte sealed record with and without a knock (Rust and TS tests); people book (linked pinned, `shielded`/`direct` tier apart from auto-accept) and knocks shown as Incoming with a notification and tray dot; Drop bundles (`transfer/dropBundle.ts`, `ui/DropCard.tsx`: `bundleId` + `count`, Accept all / Decline / Always accept, later files follow the answer); saved rooms (`lib/rooms.ts`, `roomRules.ts`: name, pin, forget, at most 30, on Home and in a room's Rooms dialog) with a switch that waits for moving files (`ui/room/roomSwitch.ts`). Checks: 690 unit tests, lint, budget (room chunk 89.0 kB after making the folder and drop cards lazy), e2e `drop-bundle`, `rooms`, `folders`, `accept`, `several-files`, `outbox`, `connect`, `join`, `room`, `fits`, `design`, `empty`, `one-on-one` all passing.

## H2 decisions (plain words)
- **Switching rooms waits instead of running two rooms at once.** A room's session writes to the one app state (people, inbox, status), so a second session in the background would show its people and files in the new room. Switching therefore waits until no file is moving, shows "Going to … when the files moving here are done" with "Switch now (they stop)" and "Stay", and then goes. Running rooms side by side needs app state per room; that belongs with the H3 workspace shell.
- **Desktop keeps saved rooms in its webview's IndexedDB**, like contacts; the Rust side has no use for them, so nothing is handed over.

## H1 findings (plain words)
- **Why relay files arrived damaged:** the relay "card" (where a device listens on the iroh relay) comes through Nostr signaling, which can deliver a message twice. Each copy made `IrohRelays.meet` throw away the stream to that device and start a new one, losing every frame still in flight. The receiver then wrote the next chunks at the wrong place (its decryptor allowed gaps), and the final hash check failed. Reproduced in `irohRelays.test.ts` (27 of 50 frames arrived before the fix). Now the same card keeps the stream, a new card carries unsent frames over, chunks must come in counter order (a gap fails at once), and a repeated chunk is skipped.
- **Why the relay crawled on a bad network:** go-back-N with a fixed 64-packet window and a 1.5 s timeout doubling to 10 s; each drop idled the stream and resent the whole window. SACK now resends only holes, usually without waiting for a timeout (`reliable.net.test.ts`: 2,000 packets at 5% loss in under 30 s simulated; the old scheme needs over 150 s).
- **Loopback numbers don't move:** on one PC the relay drops nothing, so the browser relay bench stays at 12.6-16.2 MB/s, with the pre-H1 code measured at 13.1 and 15.2 in the same session (A/B, `npx playwright test -c playwright.bench.config.ts -g "relay$"`). The 20.3 MB/s "before" row was a high outlier.

## Known issues
- **NEEDS HUMAN (native windows and BBR):** noq 1.6 has BBRv3 (`noq::congestion::Bbr3Config`) and iroh takes it through `Builder::transport_config`, but on loopback one connection moved 1 GiB in 292 s (4 MB/s) against 28-38 s with Cubic (two collapses in 6 runs), so Cubic stays. 8-16 MB stream windows (noq default 1.25 MB, which caps one stream at 12.5 MB/s on a 100 ms path) and deeper read-ahead (8 frames) both make the heap grow with transfer size in `one_gibibyte_arrives_with_flat_memory` (1 connection: +22 to +37 MiB with 8 MB windows) and pass the 48 MiB cap with 4 connections (HEAD already uses 43.5 MiB). The windows only fill because the disk is slower than loopback. Raising them needs the owner to decide on that test's memory budget. Striping (`MAX_LANES`) is unchanged: on loopback 4 connections are not faster than 1 (disk bound, 55 vs 61 MB/s).
- Scratch folder `target-doc/` (rustdoc, generated to read noq's API) could not be deleted by the run (permission). It is untracked, and `npm run lint` fails on it until it is deleted.

## In progress

## Next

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
