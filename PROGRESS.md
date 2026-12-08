# Bloop run 4 progress

## Done
- Runs 1–3 (branch `overnight-3`): A1–A14. A15 (updates) is written but unverified.
- P1: `npm run e2e:human` (real Edge and Brave). Cause of the failures: everything, including "Allow?", needed the direct link, and the relay never started without it.
- P2: connects over the encrypted relay first, then moves to direct and back; waiting screen and Allow banner; host and approval survive reloads.
- P3: Safari storage fallbacks and Settings > Connection test > "Run a full self-test".
- P4: `npm run bench`, encryption in a worker, 256 KB chunks, 4 files at once, 2 GB verified.
- P5: Ctrl+C stops everything; `npm run stop`, `check:dev`, `clean:temp`; specs remove their temp folders.
- Prep: `CLAUDE.md`, `test:quick`, `test:full`. First full run 2026-12-07: 10 of 12 stages passed (see Known issues).
- Full P1–P4 notes (root causes, evidence, speed tables): `git show 2ad748e:PROGRESS.md`.
- Q1 "stays at 1 connected" (2026-12-07): `test:full -- human` passes (13/13, 370 s). Cause found: `hash-wasm` is used only in the storage worker, so Vite's startup scan missed it. On a cold cache (each `dev`↔`dev:phone` switch) it was found mid-session, the deps folder was swapped, and a lazy room module (`Furniture.tsx`) fetched then failed. That unmounted the whole app, its connection dropped, and the other side stayed at "1 connected" (caught in `connect.spec`, Brave→Edge). Fix: Vite scans `*.worker.ts`; furniture, wallpaper, games and the editor sit in `ui/Optional.tsx`, which hides only that part when its code can't download (e2e test in `furniture.spec.ts`). The reopen case itself never failed again: 6× alone, 8× with its file, 25 reopens in a row (~0.9 s each), and the host's locks free in 1–26 ms. If it comes back, the human specs now save both sides' debug report.
- Q2 pause test (2026-12-07): passes 5/5, and fails when the sender's hold is switched off. The test's timing was wrong, not the app: up to 4 MB already handed to the connection still arrives, at about 1.25 MB/s on a direct link that has just opened (then ~14 MB/s). It now waits for the exact bar width to come to rest.
- Q3 `npm run budget` (2026-12-07): builds, prints the three budgets and exits 1 when one is over (seen: initial JS 119.5 kB of 100, room chunk 89.0 of 90, CSS 10.9 of 25). It also prints what opening a room downloads in total (130.9 kB: the room chunk plus the shared chunks it imports; no budget on that).
- Q4 lazy loading (2026-12-07): `npm run budget` passes (initial JS 119.5 → 81.6 kB, room chunk 89.0, CSS 10.9) and `test:quick` passes (116 passed, 5 skipped). The `motion` library, the Join screen and the update popup load when needed; anything using `motion` goes through `ui/lazyAnimated.tsx`. The code moved rather than shrank: opening a room now downloads 169.5 kB (was 130.9).
- Q5 `Peer` moved (2026-12-07): `transport/peer.ts` (Peer, plus a typed `PeerHost` interface that `Mesh` implements) and `transport/ctrl.ts` (the control message type). `mesh.ts` 1842 → 1212 lines, `peer.ts` 648 (split in step 6). Build, lint, budget (room chunk 89.2 kB) and `test:quick` pass (115 passed; `connect.spec` relay-to-direct timed out with 4 workers and passed alone, as in Known issues).

- Q6 `Peer` split (2026-12-07): `transport/` now has `peer.ts` (304 lines: the connection's steps, hi and verify, send), `handshake.ts` (156: PAKE, hello, descriptions and candidates over signaling), `peerKeys.ts` (100: keys from the PAKE, sealing and opening control messages), `routes.ts` (232: relay channels, direct link, route changes, drain), `fileWaits.ts` (82, with 6 new unit tests: accept/result answers, paused, aborted) and `peerHost.ts` (the interface `Mesh` implements). `Mesh` uses `p.waits`. Lint, budget and `test:quick` pass (116 passed, 5 skipped, no reruns). Room chunk 89.2 → 89.8 kB: the split costs about 0.6 kB of glue.

- Q7 sending moved (2026-12-07): `transfer/sender.ts` (229 lines) owns the send queue, the files offered this session, hashing, each attempt (offer, accept, sealed chunks, result), cancel, resend and progress. `Mesh` keeps `sendFiles`, `transferring` and `cancelSend` as one-line calls; `mesh.ts` is 1033 lines. Lint, budget (unchanged, room chunk 89.8 kB) and `test:quick` pass (114 passed; the two Known-issues flakes passed alone, and `connect.spec` passed 5/5 alone again).

- Q8 receiving moved (2026-12-07): `transfer/receiver.ts` (274 lines) owns offers (ask first or take at once), Accept and Decline, the quota check, storing sealed chunks, progress back to the sender, pause, cancel, the sender's abort, "no longer has the file" and the receiver's Retry. `Mesh` keeps one-line calls; `mesh.ts` is 829 lines. Lint, budget (unchanged, room chunk 89.8 kB) and `test:quick` pass (115 passed; `connect.spec` relay-to-direct timed out with 4 workers and passed alone, as in Known issues).

- Q9 door moved (2026-12-07): `transport/door.ts` (211 lines) owns the host token, a joiner waiting for the host, devices waiting at the door, the knock and join sounds, Allow, Deny, lock, safety-code reject, held messages, and code guessers. `mesh.ts` is 746 lines. The move put the room chunk at 90.1 kB, so offline pairing's text codec moved to `lib/bundle.ts`, loaded only when pairing offline (room chunk 89.9 kB). Lint, budget, `npx vitest run offline` and `test:quick` pass (116 passed, 5 skipped, no reruns).

- Q10 `mesh.ts` split (2026-12-07): `mesh.ts` is 299 lines (was 746), a session that ties the parts together. New: `transport/signaling.ts` (101: socket, ICE token, relay frames), `transport/roster.ts` (164: connections, presence, restart, hang up, ghosts, targets), `transport/serverMsgs.ts` (74), `transport/offlinePair.ts` (24), `transfer/control.ts` (48: transfer control messages), `room/messages.ts` (177: text, chat, typing, ask, names, linking, decor), `room/alert.ts`, `room/keys.ts` (changed-key check), `room/fresh.ts`. The UI now calls `mesh.door`, `mesh.receiver`, `mesh.sender` and `mesh.messages`; the `__bloop` test hooks are unchanged. Offline pairing's SDP packing (`transport/offlineSdp.ts`) loads on demand, so `lib/offline.ts` left the room chunk (90.7 → 89.9 kB). Lint, budget and `test:quick` pass (116 passed, 5 skipped, no reruns; includes offline pairing in `room.spec.ts`).

- Q11 `People.tsx` split (2026-12-08): `ui/People.tsx` is 212 lines (was 1169), with desks, drag logic, toolbar, menus, badges and the pending chip in `ui/people/` (largest: `PersonDesk.tsx`, 289). The "Devices and safety" dialog now loads on first open, keeping the room chunk at 89.5 kB (90.4 without that). Lint, budget and `test:quick` pass (116 passed, 5 skipped, no reruns).
- Q12 `Room.tsx` and `store.ts` split (2026-12-08): `ui/Room.tsx` is 122 lines (was 452), with the header, alerts, phone tabs, empty room, first-visit hint and session hook in `ui/room/`. `store.ts` is 253 lines; loading and saving preferences moved to `prefs.ts`. Lint, budget (room chunk 89.7 kB) and `test:quick` pass (115 passed; `connect.spec` relay-to-direct timed out with 4 workers and passed alone, as in Known issues).

## In progress
13. Q: split `lib/gameCtl.ts`, `ui/games/Games.tsx`, `ui/Settings.tsx` and `ui/decor/Editor.tsx`.
   Done when: each is under about 300 lines and `test:quick` passes.

## Next
Q: lean, modular foundation (behaviour unchanged, no edits to test assertions)

14. Q: move browser, desktop and iOS checks into `platform/`.
   Done when: a search for `userAgent` and `__TAURI` finds them only in `platform/`, and `test:quick` passes.
15. Q: remove dead code and unused dependencies (`npx knip`).
   Done when: knip reports nothing unexplained and `test:quick` passes.
16. Q: add first-screen timing (under 1 s) to `budget`, and a long-session memory test (chat and 50 transfers).
   Done when: both run and pass, with numbers in the Done line.
17. Q: write `docs/architecture.md` (one-page module map, a reason for each dependency).
   Done when: every runtime dependency is listed.
18. Q check: `test:full`, every stage once.
   Done when: all stages pass, or each failure is under Known issues.

C: account-free connectivity (`docs/connectivity.md`; read its Verification notes first). The old path stays until its replacement works.

19. [hard] C1: new Rust crate `net/` with iroh 1.x (`default-features = false`, `tls-aws-lc-rs`) and rustls `prefer-post-quantum`; add `cargo test` to `test:full -- base` and CI, and the commands to CLAUDE.md.
   Done when: `cargo test` connects two endpoints over loopback, the log shows X25519MLKEM768, and `test:full -- base` runs it.
20. C1: IPv6 and the port mapper on; link `net/` into the desktop app.
   Done when: an IPv6 loopback test passes, the desktop build succeeds and the installer size is in the Done line.
21. [hard] C2: build endpoints without n0 DNS publishing or lookup (`presets::Minimal`, relay mode set explicitly).
   Done when: a test confirms no publish request is sent and a relay is still configured.
22. [hard] C3: Ed25519 identity key in the OS key store (with a fallback and migration); a separate endpoint key, replaced regularly.
   Done when: tests cover create, reload, fallback, migration and replacement.
23. [hard] C3: pairing to a 256-bit pair secret: QR payload, and a short code with SPAKE2 (the `spake2` crate in `pake/`).
   Done when: two in-process devices pair through a mock relay and a wrong code fails.
24. [hard] C3: 6-digit safety number, and each side signs a fresh challenge on every connection.
   Done when: both numbers match and a wrong identity is refused.
25. [hard] C3: pairing screen (show or scan or paste the QR, enter a code, compare the safety number).
   Done when: `test:quick` covers pairing two pages and the contact survives a reload.

**Hand test gate before C4: DONE** (iroh-doctor, 2026-12-07). C4 to C14 may start.
- eduroam: UDP v4 yes, IPv6 no, NAT mapping varies by destination (hard NAT), nearest n0 relay use1 ~23 ms.
- Phone hotspot (mobile data): UDP v4 yes, IPv6 no, easy NAT, use1 ~49 ms.
- Home Wi-Fi: not tested yet.
- Expected: eduroam to an easy-NAT network hole punches directly (iroh 1.0, hard + easy); eduroam to eduroam needs relay or Tor; same campus uses Nearby. No design change.
- One campus only: no path or fallback is removed, simplified or moved down because of this.

26. [hard] C4: rendezvous record: new keys per day and per direction (HKDF from the pair secret), encrypted, under 1,000 bytes.
   Done when: unit tests show both sides derive the same keys, pairs are unlinkable, an outsider cannot read it and the size holds.
27. [hard] C4: publish and resolve it on the Mainline DHT through a custom iroh `AddressLookup`.
   Done when: a contact resolves on a local test DHT and an outsider cannot find or read it.
28. [hard] C4: record contents follow trust: contacts start Untrusted and get only an onion address; direct addresses only for Trusted.
   Done when: tests show no IP address in an Untrusted record, and none readable in any record.
29. [hard] C5: send the same record as a short-lived Nostr event to several public relays.
   Done when: it resolves against a local test relay with UDP disabled.
30. [hard] C5: find Trusted contacts on the local network with `iroh-mdns-address-lookup` (replaces the old LAN mode).
   Done when: two endpoints find each other in a test and nothing is announced for Untrusted contacts.
31. [hard] C6: file layer: 1 MiB chunks, AES-256-GCM (XChaCha20-Poly1305 without AES instructions), BLAKE3, random file key.
   Done when: round trips pass, and tampered, reordered, repeated and cut-short data is refused.
32. [hard] C6: encrypted manifest (names, sizes, folders) and resume from any chunk.
   Done when: tests resume from several points and no name is readable on the wire.
33. [hard] C6: stream to and from disk; partial name until verified; clean file names, refuse path escapes, never overwrite.
   Done when: hostile-name tests pass and an interrupted file never appears under its real name.
34. [hard] C6: seal benchmark; tune the release settings for the crypto (`opt-level = "s"` now).
   Done when: one core seals at 300 MB/s or more and the number is in the Done line.
35. [hard] C6: send files between two iroh endpoints with the file layer, with no size or count limit.
   Done when: `cargo test` sends 1 GB on localhost (skipped under 15 GB free) and 10,000 small files; hashes match and memory stays flat.
36. [hard] C6: `npm run bench:native`, file to file with both encryption layers; try 1 and 4 streams and keep parallel only if it helps.
   Done when: at least 500 MB/s is recorded, or the numbers show the disk is the limit.
37. Desktop: real file paths (native picker and drag-and-drop) behind a `platform/` adapter.
   Done when: unit tests cover the adapter and `test:quick` passes (browsers unchanged).
38. [hard] Desktop: Tauri commands to offer, accept and report progress; nothing is sent before approval and no file bytes enter the webview.
   Done when: command tests pass and the desktop build succeeds.
39. [hard] Desktop: use the iroh path in the send queue when both ends are the app (capability swapped inside the existing encrypted channel), falling back to the current path.
   Done when: unit tests cover app, browser and mixed pairs, and with iroh blocked the file arrives the old way with no error.
40. [hard] Desktop: pause, resume (from verified chunks) and cancel on the new path.
   Done when: tests cover all three and cancel leaves no partial file.
41. [hard] C7: path racer as pure logic: start every path, keep the best, move up or down mid-transfer.
   Done when: a simulated transfer moves from relay to direct without restarting, and one cut halfway still verifies.
42. [hard] C7: n0 public relay first, then hole punch over IPv6 and IPv4; hook to start Tor after a few seconds without a direct path.
   Done when: against a local test relay, a connection starts relayed and becomes direct; with UDP disabled, a file completes over the relay with no user action.
43. C7: show Nearby, Direct, Relay, Tor or Slow route; remove the "Direct only" setting (users choose only Trust and Private mode).
   Done when: `test:quick` passes with every label covered.
44. C7: Trust button on each contact, a suggestion after repeated exchanges (never automatic), and the Private mode switch. Not enforced yet.
   Done when: tests cover the suggestion, and removing trust is saved at once.
45. [hard] Desktop: the new path keeps accept rules, receiving from the tray, save location and queued sends that exist by now.
   Done when: each existing one has a test on the new path.
46. [hard] C8: spike: how the iroh relay client trusts a home relay (Let's Encrypt IP certificate or one pinned at pairing; browsers cannot pin).
   Done when: a short finding is in this file, saying what browsers can use.
47. [hard] C9: embed `iroh-relay` in the desktop app, off by default, port-mapped, using the C8 finding.
   Done when: it starts and stops cleanly in tests and the desktop build succeeds.
48. [hard] C9: the home relay serves only the owner's contacts, and joins the racer before n0.
   Done when: two endpoints with UDP disabled send a file through it on loopback with the racer picking it by itself, and a stranger is refused.
49. [hard] C10: `arti-client` onion service with restricted discovery (an experimental feature, see Verification notes).
   Done when: an in-app test connects to its own onion service and sends 10 MB.
50. [hard] C10: Tor as a path: last fallback, and Private mode for discovery as well as data (no DHT).
   Done when: tests show Private mode starts no direct, relay or UDP path; with UDP disabled and relays unreachable, a file completes over Tor by itself.
51. [hard] C10: bridges: ship the helper programs on desktop, switch to WebTunnel then Snowflake when plain Tor is blocked, and "Always hide Tor use".
   Done when: with plain Tor blocked in a test it switches by itself and a file arrives and verifies; installer size is in the Done line.
52. [hard] C10: enforce trust in the desktop app: Untrusted contacts get only Tor and Nearby. Browser peers wait for the owner's answer under NEEDS HUMAN.
   Done when: tests show no direct or relay attempt and no IP address sent to an Untrusted contact.
53. C11: Windows Wi-Fi Direct legacy access point that starts and stops from the app.
   Done when: it starts and stops cleanly; the cross-device run is a hand test.
54. [hard] C11: Nearby screen: QR join code (network name, password, one-time secret), connect over that link, reconnect to the old network after.
   Done when: tests cover the QR payload and the restore step; with internet, relays, DHT and Nostr blocked, a file completes over the local link (simulated on loopback).
55. C12: Tauri Android project that builds with `net/` inside. If the Android SDK is missing, record it under NEEDS HUMAN.
   Done when: a debug APK builds, or the missing tool is recorded.
56. C12: Android Wi-Fi Aware plugin (Kotlin).
   Done when: it builds and its unit tests pass.
57. C12: Android local-only hotspot fallback.
   Done when: it builds and its unit tests pass.
58. C12: iOS Wi-Fi Aware plugin (Swift). Building it needs a Mac: write it and record that under NEEDS HUMAN.
   Done when: the plugin and its tests are written and the Mac step is recorded.
59. [hard] C13: Capsule: export a transfer as one encrypted `.beam` file for a paired contact, and import it.
   Done when: a round trip works and any other key fails; with every live path blocked, the app offers a Capsule by itself and the imported file verifies.
60. C14: connection test in Rust: UDP, IPv6, NAT type, relay and Tor reachability.
   Done when: it runs on loopback and results are stored only on the device.
61. C14: diagnostics screen with a shareable text report, joined with the existing self-test.
   Done when: the report is produced in a test and holds no readable IP address.
61a. [hard] C check: hostile networks, one test each, through the path racer with no route setting: UDP fully blocked; only the TCP relay port (standing for 443) open; UDP, relays and plain Tor blocked (bridges); no internet (Nearby); no live path at all (Capsule).
   Done when: each test blocks those paths itself, the transfer completes and verifies, and `test:full -- base` runs them.

W: leave Cloudflare, one step at a time (every step keeps `test:quick` passing and the app connecting)

62. W: put signaling behind one interface in `transport/`, with the Worker as its first implementation.
   Done when: no other module imports `partysocket` and `test:quick` passes.
63. [hard] W: our own signaling over public Nostr relays (Trystero-style; PAKE still before SDP; topics hashed from the room code).
   Done when: two pages connect through a local test relay and a capture shows only ciphertext.
64. [hard] W: the same over BitTorrent WebSocket trackers.
   Done when: two pages connect through a local test tracker.
65. [hard] W: move what the Worker enforced into the host: code-guess limit, room lock, room size, seat kept across reloads.
   Done when: the cases in `admit.test.ts` and `lock.test.ts` pass against the host logic.
66. [hard] W: run Worker, Nostr and trackers together and use whichever connects; the CSP lists the exact public hosts.
   Done when: `test:quick` passes with the Worker running and with it stopped.
67. W: replace `stun.cloudflare.com` and `/ice` with a fixed list of account-free public STUN servers.
   Done when: a search for `stun.cloudflare` finds nothing in `web/` and `test:quick` passes.
68. [hard] W: the C6 file layer in the browser (the same Rust compiled to WebAssembly, lazy-loaded). Needs C6.
   Done when: shared test vectors pass in both and `budget` passes.
69. W: spike: iroh in WebAssembly (relay only), its size and load time. Needs C1.
   Done when: a page and a native endpoint exchange bytes through a local relay and the size is recorded.
70. [hard] W: browser and app use the iroh relay over WebSockets when WebRTC fails (home relay if present, else n0), alongside the old relay.
   Done when: with WebRTC blocked and the Worker stopped, a file arrives and verifies.
71. W: self-test without the server echo partner.
   Done when: it passes with the Worker stopped.
72. W: spike: desktop answering browsers from Rust (`iroh-webrtc-transport` is alpha, or a plain WebRTC crate). Until it works, the webview keeps answering.
   Done when: a short finding is in this file.
73. W: `dev`, Playwright and the human suite use a local Nostr relay and local iroh relay instead of `wrangler`.
   Done when: `test:quick` and `test:full -- human` pass without starting the Worker.
74. W: delete the Worker: `signal/`, the Durable Object relay, TURN and `/ice` code, `partysocket`, `wrangler`. Only when every W item above is Done.
   Done when: `test:quick` and `human` pass, and two browsers connect once through the real public relays with nothing local but the web app.
75. W: build the browser client as one self-contained HTML file with its CSP inside (replaces Cloudflare Pages).
   Done when: opened from disk, two copies connect and send a file, or what a `file:` page cannot do is under Known issues.
76. W: remove deploy scripts, `VITE_SIGNAL_HOST`, `PAGES_PROJECT`, `_headers` and `DEPLOY.md`; update `release.yml`, `release.mjs`, `RELEASING.md`, README and CLAUDE.md.
   Done when: a search for `cloudflare`, `wrangler` and `VITE_SIGNAL_HOST` finds only history and design docs, and `test:quick` passes.
77. W: About screen says who can see what (relays, DHT, Nostr, Tor, STUN) instead of Cloudflare; add a privacy page and licence link; run `check:dev` in CI. The `settings.spec.ts` line expecting "Cloudflare" changes with it (owner decision).
   Done when: an e2e test finds them and `ci.yml` runs `check:dev`.
78. C and W: two copies of the built app on one PC send a file over iroh (test-only way past the single-instance lock, left out of release builds); time it.
   Done when: a scripted run verifies the file at 500 MB/s or more, or the reason is under Known issues.
79. [hard] C and W: security review of pairing, records, relays, Tor, Nearby, file paths and what a peer can send.
   Done when: findings are fixed, or listed under Known issues as NEEDS HUMAN.
80. C and W check: `test:full`, every stage once.
   Done when: all stages pass, or each failure is under Known issues.

N: the new features (details in OVERNIGHT.md, Tier 1)

81. N1: colour tokens for the dark and light "fiber-optic" themes.
   Done when: `npm run contrast` and `test:quick` pass.
82. N1: glowing fiber strands between desks, with travelling tips; animation pauses when the tab is hidden.
   Done when: a test shows the animation stops when hidden.
83. N1: the "bloom" burst on file arrival, gradient wordmark, glowing primary buttons, and "Reduce effects" turning them static.
   Done when: `test:quick` passes with Reduce effects covered.
84. N1: screenshots (desktop and phone, both themes) reviewed, and a frame-rate trace of the room.
   Done when: 55 fps or more is recorded and `budget` passes.
85. N2: scale desks, avatars and furniture so rooms of 1–8 look full.
   Done when: screenshots with 1, 2, 4 and 8 people are reviewed and `fits.spec.ts` passes.
86. N2: waiting people stand at the door; connecting people walk to their desk (no separate card).
   Done when: e2e tests cover both.
87. N2: empty room shows the code and "Share this code"; send bar says "Waiting for someone to join"; a lone device is auto-picked.
   Done when: an e2e test covers the empty state and auto-pick.
88. [hard] N3: contacts stored only on the device ("Save to my people"; linked devices automatic) and a People list.
   Done when: unit tests pass and contacts survive a reload in e2e.
89. N3: presence (Available, Open now, Offline) on cards and desks, from the C4 and C5 records.
   Done when: e2e shows Offline, then Open now, then Offline.
90. N3: the offline send queue on the sender's device, surviving reloads.
   Done when: unit tests cover queue, cancel and reload (copy on web, reference on desktop).
91. N3: send the queue when both are online; queued parcels and card in the room.
   Done when: e2e queues while the other is closed, reloads the sender, and the files arrive and verify.
92. [hard] N3: open a 1-on-1 with a contact without a room code.
   Done when: e2e covers it and what reaches relays holds no names, keys or filenames.
93. N4: tray icon, close hides to tray, single instance.
   Done when: unit tests for close behaviour pass and the desktop build succeeds.
94. N4: launch at login (on by default, explained on first run) and the tray menu.
   Done when: the toggle persists and the desktop build succeeds.
95. N4: tray states (unread, receiving, do not disturb); no room animation while hidden.
   Done when: unit tests cover the state choice.
96. N4: receive while hidden: native notification for approval, auto-accepted files saved to the download folder.
   Done when: tests cover the rules and the desktop build succeeds.
97. N4: macOS and Linux tray code in CI; script a launch of the built Windows app and measure idle CPU and RAM.
   Done when: numbers are in the Done line, and anything unscriptable is under Known issues as NEEDS HUMAN.
98. [hard] N5: accept rules per OVERNIGHT.md "Owner decisions": ask first for everyone except your own linked devices; "Always accept from <name>".
   Done when: e2e shows an unknown person needs Accept, a linked device doesn't, and "Always accept" persists; queued files follow the same rules.
99. N check: `test:full`, every stage once.
   Done when: all stages pass, or each failure is under Known issues.

A: updates

100. A15-finish: build the desktop app with updater artifacts off, then `test:full` (includes the large-file tests).
   Done when: the build succeeds and all stages pass.

F: finish

119. F: Safari database fallback: save large files without holding them in memory, or write down why it can't.
   Done when: a unit test covers it, or the limit is under Known issues as NEEDS HUMAN.
120. F: profile 100 small files (about 8 per second now) and fix what is cheap to fix.
   Done when: before and after numbers are in the Done line.
121. F: run the intermittent firefox tests (`scene.spec.ts` drag, `notify.spec.ts`, `settings.spec.ts` names) with `--repeat-each=5` and fix what fails.
   Done when: they pass 5 times each.
122. F: 10 GB transfer test (skip unless 45 GB is free), with memory measured.
   Done when: it verifies with each page under 500 MB, or the reason it was skipped is recorded.
123. F1: contrast, and regenerate every screenshot listed in OVERNIGHT.md F1.
   Done when: `npm run contrast` passes and each screenshot has been looked at.
124. F2: pr-review-toolkit on the branch; fix real issues.
   Done when: findings are fixed or noted, and `test:quick` passes.
125. F2: rebuild the desktop app; write `TESTING.md` (the hand tests in `docs/connectivity.md`) and `MORNING.md` (contents in OVERNIGHT.md F2).
   Done when: both files exist and the build succeeds.

Nice-to-have extras (B, G, L) come last, so core work and connectivity are done first. Order is by position, not number.

B: extras (spec sections 5, 6, 8)

101. B1: connection line styles by time connected, and transfer tiers with a skippable celebration, as fiber strands.
   Done when: seeded counts render the right style and tier.
102. B1: profile badge and Achievements page (about 15).
   Done when: tests pass and a capture shows no counters leave the device.
103. [hard] B3: folder send, keeping structure, rejecting `..` and absolute paths, keeping both on a name clash.
   Done when: e2e sends 500 files intact and unit tests reject unsafe paths.
104. B3: "Send this first" and "Saved" receipts per device.
   Done when: e2e covers both.
105. B3: "Send again" and "Rename for this transfer".
   Done when: e2e covers both.
106. B4: send a private copy (strip EXIF and GPS, preview what's removed).
   Done when: unit tests on fixture images show GPS gone.
107. B4: crop or cover with solid blocks, flattened.
   Done when: tests show pixels outside the cover unchanged.
108. B4: clean a link (`utm_*`, `fbclid`, `gclid`), leaving signed or unknown parameters.
   Done when: unit tests pass.
109. B5: bandwidth cap and pause on metered connections.
   Done when: a test shows the cap limits measured throughput.
110. B5: desktop save location with "Show in Explorer/Finder"; history local and clearable.
   Done when: the location persists and clearing is tested.
111. B check: `test:full`, every stage once.
   Done when: all stages pass, or each failure is under Known issues.

G: guest pass

112. [hard] G: guest pass (one-use, expiring invite link for one transfer).
   Done when: e2e shows it works once and is refused after use or expiry.
113. G check: `test:full`, every stage once.
   Done when: all stages pass, or each failure is under Known issues.

L: the spec's "Later" extras (owner decision 2026-12-07)

114. L: smaller copy of an image before sending, converted on the device, with the output size shown first.
   Done when: unit tests pass and the original is untouched.
115. L: smaller copy of a video using only what the browser provides (no large dependency).
   Done when: it works where supported and is hidden elsewhere, or why it cannot be done is recorded under Known issues as NEEDS HUMAN.
116. L: contact sheet and video preview: send previews first, originals on request.
   Done when: e2e shows previews arriving and an original sent only when asked for.
117. L: pack a handoff: files plus a "start here" note as one encrypted delivery.
   Done when: e2e shows the note and files arriving together.
118. L: check: `test:full`, every stage once.
   Done when: all stages pass, or each failure is under Known issues.

FINISH

126. FINAL: run npm run test:full once, fix any failures, review Known issues, update README. Done when: test:full passes, Known issues lists only things that need a human decision. Then write ALL WORK COMPLETE at the top of PROGRESS.md and commit.

## Known issues
**Open (a step above handles each)**
- `test:quick` runs 4 browsers at once, so timing tests can fail there and pass on their one rerun alone. Seen: `connect.spec.ts` relay-to-direct mid-file, `scene.spec.ts` device merge drag.
- Room chunk is 89.7 kB gzipped, 0.3 kB under its budget (offline pairing and person details are already lazy). The next change that pushes it over should lazy-load another room part that isn't needed at once (e.g. `RequestDialog`) instead of loosening the budget. `npm run budget` fails if it goes over.
- With "Direct only" and no direct path, the other side only sees "isn't answering". (goes away when C7 removes the setting)
- Safari database fallback: saving a large file loads it into memory. (step 119)
- 100 small files manage about 8 per second, not profiled. (step 120)
- Intermittent in firefox during P1–P3: `scene.spec.ts` drag, `notify.spec.ts`, `settings.spec.ts` names. (step 121)

**NEEDS HUMAN: decisions**
- iPhone distribution: the App Store needs $99 a year and a free install expires after 7 days. Ask whether your university is in Apple's iOS Developer University Program, then decide.
- Download hosting: installers, updates and the web client need some host account. The release workflow and updater now point at GitHub. Where should they live?
- Browsers and trust: a browser has neither Tor nor Nearby, and new contacts and room guests are Untrusted. May browser sessions use direct and relay paths (showing your IP), or should they only reach Trusted contacts?
- Installer budget (12 MB): iroh, Arti, the relay server and bridge programs are unlikely to fit. New budget, or download bridges only when needed?
- "Always hide Tor use" and the optional home relay are user choices, beyond "only Trust and Private mode". Keep both?
- Arti's restricted discovery is an experimental feature. Use it anyway (the plan does)?
- SPAKE2: keep the current `spake2` crate (not RFC 9382 wire format, unaudited; the plan does), or switch?
- Web Push (old B2) needed a Worker. Drop it, or have the desktop app send pushes straight to the push service?
- Bluetooth (old C2) is not in the design, so it left Next. Confirm.
- Phone apps: no C item builds a full phone app, and iOS needs a Mac. Add a milestone?

**NEEDS HUMAN: hand tests to run** (note the path chosen and MB/s for each pair)
- [x] On eduroam, run the diagnostics (iroh-doctor until C14 exists): UDP out yes or no, public IPv6 yes or no, NAT type, relay latency.
- [x] Repeat on phone mobile data.
- [ ] Repeat on a home Wi-Fi network.
- [ ] Transfer eduroam to mobile data.
- [ ] Transfer eduroam to a home network.
- [ ] Transfer eduroam to eduroam, different buildings.
- [ ] Transfer eduroam to eduroam, same room, with Nearby off, then with Nearby on.
- [ ] Nearby: Windows to iPhone, Windows to Android, iPhone to Android.
- [ ] Block n0's relays in the Windows hosts file and confirm a transfer still finishes through the home relay or Tor.
- [ ] Private mode on eduroam, first without bridges, then with Snowflake or WebTunnel.
- [ ] Capsule: export to a USB stick, import on the other device, and confirm a third device cannot open it.
- [ ] Real iPhone install and transfer.

**NEEDS HUMAN: earlier**
- NEEDS HUMAN: no real iPhone or Safari has been tried. Run Settings > Connection test on the iPhone and paste the report.
  Do it later yourself; nothing to answer now
- NEEDS HUMAN: the setting on the owner's PC that blocked the direct link is unconfirmed. "Copy debug info" shows it.
  Later: click "Copy debug info" and paste it into a run
- NEEDS HUMAN: direct speed in the browser is 17–28 MB/s, not the 40 target; a bare data channel is no faster here.
  The desktop path is replaced by iroh. Two-machine test later by me (target 150 MB/s or more; 10 Gb if available).
- NEEDS HUMAN: a 2 GB transfer keeps each page under 500 MB, but the whole browser reaches about 850 MB. Does the budget mean the page?
  Budget means per page. Accept.
- NEEDS HUMAN: releasing needs a GitHub repository, the updater public key and `OWNER/REPO` in `tauri.conf.json` (`RELEASING.md`). No Cloudflare deploy any more.
  Do it manually later; runs should not attempt it.
