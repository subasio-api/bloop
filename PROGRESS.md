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

## In progress

## Next
Q: lean, modular foundation (behaviour unchanged, no edits to test assertions)

1. Q: find why `e2e/human/failures.spec.ts` "a host who closed the window" can stay at "1 connected", and fix the cause.
   Done when: the cause is written here and `npm run test:full -- human` passes.
2. Q: fix the intermittent `e2e/chat-files.spec.ts` "pausing a file stops the bytes" (progress moved from 0 to 1 while paused). Decide whether the app or the test's timing is wrong; keep what it proves.
   Done when: `npx playwright test chat-files -g pausing --project=chromium --repeat-each=5` passes.
3. Q: add `npm run budget` for initial JS (100 kB), room chunk (90 kB) and CSS (25 kB), all gzipped; replace the 150 kB limit in `scripts/size-report.mjs`.
   Done when: it prints the three numbers and exits non-zero when one is over.
4. Q: lazy-load what the first screen doesn't need.
   Done when: `npm run budget` passes and `test:quick` passes.
5. Q: move the `Peer` class out of `web/src/mesh.ts` into `transport/`.
   Done when: build, lint and `test:quick` pass.
6. Q: split that `Peer` module (handshake, channel messages, file waits).
   Done when: each new file is about 300 lines or less and `test:quick` passes.
7. Q: move sending out of `mesh.ts` into `transfer/`.
   Done when: `test:quick` passes.
8. Q: move receiving out of `mesh.ts` into `transfer/`.
   Done when: `test:quick` passes.
9. Q: move the door (hold, knock, allow, deny, reject) out of `mesh.ts`.
   Done when: `test:quick` passes.
10. Q: split the rest of `mesh.ts` (control messages, signaling, room actions).
    Done when: no file from it is over about 300 lines and `test:quick` passes.
11. Q: split `web/src/ui/People.tsx` (desks, menus, badges).
    Done when: each file is about 300 lines or less and `test:quick` passes.
12. Q: split `ui/Room.tsx` and `store.ts`.
    Done when: both are under about 300 lines and `test:quick` passes.
13. Q: split `lib/gameCtl.ts`, `ui/games/Games.tsx`, `ui/Settings.tsx` and `ui/decor/Editor.tsx`.
    Done when: each is under about 300 lines and `test:quick` passes.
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

N: the new features (details in OVERNIGHT.md, Tier 1)

19. N1: colour tokens for the dark and light "fiber-optic" themes.
    Done when: `npm run contrast` and `test:quick` pass.
20. N1: glowing fiber strands between desks, with travelling tips; animation pauses when the tab is hidden.
    Done when: a test shows the animation stops when hidden.
21. N1: the "bloom" burst on file arrival, gradient wordmark, glowing primary buttons, and "Reduce effects" turning them static.
    Done when: `test:quick` passes with Reduce effects covered.
22. N1: screenshots (desktop and phone, both themes) reviewed, and a frame-rate trace of the room.
    Done when: 55 fps or more is recorded and `budget` passes.
23. N2: scale desks, avatars and furniture so rooms of 1–8 look full.
    Done when: screenshots with 1, 2, 4 and 8 people are reviewed and `fits.spec.ts` passes.
24. N2: waiting people stand at the door; connecting people walk to their desk (no separate card).
    Done when: e2e tests cover both.
25. N2: empty room shows the code and "Share this code"; send bar says "Waiting for someone to join"; a lone device is auto-picked.
    Done when: an e2e test covers the empty state and auto-pick.
26. N3: contacts stored only on the device ("Save to my people"; linked devices automatic) and a People list.
    Done when: unit tests pass and contacts survive a reload in e2e.
27. N3: pairwise rendezvous ids (HKDF).
    Done when: unit tests show both sides derive the same id and pairs are unlinkable.
28. N3: rendezvous Durable Object with hibernating sockets, one socket per device.
    Done when: Worker unit tests pass and it stores no names or keys.
29. N3: presence (Available, Open now, Offline) on cards and desks.
    Done when: e2e shows Offline, then Open now, then Offline.
30. N3: the offline send queue on the sender's device, surviving reloads.
    Done when: unit tests cover queue, cancel and reload (copy on web, reference on desktop).
31. N3: send the queue when both are online; queued parcels and card in the room.
    Done when: e2e queues while the other is closed, reloads the sender, and the files arrive and verify.
32. N3: open a 1-on-1 with a contact without a room code.
    Done when: e2e covers it and a captured server frame holds no names, keys or filenames.
33. N4: tray icon, close hides to tray, single instance.
    Done when: unit tests for close behaviour pass and the desktop build succeeds.
34. N4: launch at login (on by default, explained on first run) and the tray menu.
    Done when: the toggle persists and the desktop build succeeds.
35. N4: tray states (unread, receiving, do not disturb); no room animation while hidden.
    Done when: unit tests cover the state choice.
36. N4: receive while hidden: native notification for approval, auto-accepted files saved to the download folder.
    Done when: tests cover the rules and the desktop build succeeds.
37. N4: macOS and Linux tray code in CI; script a launch of the built Windows app and measure idle CPU and RAM.
    Done when: numbers are in the Done line, and anything unscriptable is under Known issues as NEEDS HUMAN.
38. N5: accept rules per OVERNIGHT.md "Owner decisions": ask first for everyone except your own linked devices; "Always accept from <name>".
    Done when: e2e shows an unknown person needs Accept, a linked device doesn't, and "Always accept" persists; queued files follow the same rules.
39. N check: `test:full`, every stage once.
    Done when: all stages pass, or each failure is under Known issues.

A: updates

40. A15-finish: build the desktop app with updater artifacts off, then `test:full` (includes the large-file tests).
    Done when: the build succeeds and all stages pass.

B: extras (spec sections 5, 6, 8)

41. B1: connection line styles by time connected, and transfer tiers with a skippable celebration, as fiber strands.
    Done when: seeded counts render the right style and tier.
42. B1: profile badge and Achievements page (about 15).
    Done when: tests pass and a capture shows no counters leave the device.
43. B2: Worker `/push` with VAPID: generic text, rate limited, stores nothing.
    Done when: tests with a mocked push service pass.
44. B2: subscribe from the app and share only with linked or verified devices; iOS "Allow" button.
    Done when: tests pass; the real iPhone test is under Known issues as NEEDS HUMAN.
45. B3: folder send, keeping structure, rejecting `..` and absolute paths, keeping both on a name clash.
    Done when: e2e sends 500 files intact and unit tests reject unsafe paths.
46. B3: "Send this first" and "Saved" receipts per device.
    Done when: e2e covers both.
47. B3: "Send again" and "Rename for this transfer".
    Done when: e2e covers both.
48. B4: send a private copy (strip EXIF and GPS, preview what's removed).
    Done when: unit tests on fixture images show GPS gone.
49. B4: crop or cover with solid blocks, flattened.
    Done when: tests show pixels outside the cover unchanged.
50. B4: clean a link (`utm_*`, `fbclid`, `gclid`), leaving signed or unknown parameters.
    Done when: unit tests pass.
51. B5: bandwidth cap and pause on metered connections.
    Done when: a test shows the cap limits measured throughput.
52. B5: desktop save location with "Show in Explorer/Finder"; history local and clearable.
    Done when: the location persists and clearing is tested.
53. B6: encrypted `.bloop` export and import (age format) for a verified device.
    Done when: round trip passes and the wrong device can't open it.
54. B check: `test:full`, every stage once.
    Done when: all stages pass, or each failure is under Known issues.

C: offline and extras

55. C1: desktop LAN discovery (mDNS) with no internet.
    Done when: two instances on loopback find each other in a test.
56. C1: local WebSocket signaling with the same keys and encryption.
    Done when: an integration test sends a file between two instances; a real-network test is NEEDS HUMAN.
57. C2: Bluetooth behind an "Experimental" toggle (text, links, small files); update `docs/bluetooth.md`.
    Done when: it compiles and is unit tested; the two-device test is NEEDS HUMAN.
58. C3: guest pass (one-use, expiring invite link for one transfer).
    Done when: e2e shows it works once and is refused after use or expiry.
59. C: keep the desktop identity key in the OS keychain where available (spec 3.3).
    Done when: tests cover migration and fallback, and the desktop build succeeds.
60. C check: `test:full`, every stage once.
    Done when: all stages pass, or each failure is under Known issues.

L: the spec's "Later" extras (owner decision 2026-12-07)

61. L: smaller copy of an image before sending, converted on the device, with the output size shown first.
    Done when: unit tests pass and the original is untouched.
62. L: smaller copy of a video using only what the browser provides (no large dependency).
    Done when: it works where supported and is hidden elsewhere, or why it cannot be done is recorded under Known issues as NEEDS HUMAN.
63. L: contact sheet and video preview: send previews first, originals on request.
    Done when: e2e shows previews arriving and an original sent only when asked for.
64. L: pack a handoff: files plus a "start here" note as one encrypted delivery.
    Done when: e2e shows the note and files arriving together.
65. L: check: `test:full`, every stage once.
    Done when: all stages pass, or each failure is under Known issues.

F: finish

66. F: with "Direct only" and no direct path, tell the other side why (now "isn't answering").
    Done when: a test shows the message.
67. F: Safari database fallback: save large files without holding them in memory, or write down why it can't.
    Done when: a unit test covers it, or the limit is under Known issues as NEEDS HUMAN.
68. F: profile 100 small files (about 8 per second now) and fix what is cheap to fix.
    Done when: before and after numbers are in the Done line.
69. F: run the intermittent firefox tests (`scene.spec.ts` drag, `notify.spec.ts`, `settings.spec.ts` names) with `--repeat-each=5` and fix what fails.
    Done when: they pass 5 times each.
70. F: 10 GB transfer test (skip unless 45 GB is free), with memory measured.
    Done when: it verifies with each page under 500 MB, or the reason it was skipped is recorded.
71. F: About screen lists the promises and what Cloudflare can see; add a privacy page and licence link; run `check:dev` in CI.
    Done when: an e2e test finds them and `ci.yml` runs `check:dev`.
72. F1: contrast, and regenerate every screenshot listed in OVERNIGHT.md F1.
    Done when: `npm run contrast` passes and each screenshot has been looked at.
73. F2: pr-review-toolkit on the branch; fix real issues.
    Done when: findings are fixed or noted, and `test:quick` passes.
74. F2: rebuild the desktop app; write `TESTING.md` (spec section 9 network table) and `MORNING.md` (contents in OVERNIGHT.md F2).
    Done when: both files exist and the build succeeds.
T: NATIVE FAST TRANSFER (desktop app only)
Goal: app-to-app speed limited by the network, not the app: at least 150 MB/s on a fast local network, scaling toward 1 GB/s on 10 Gb links.
- Used only when both ends are the desktop app. Browsers and phones keep the current WebRTC path unchanged, and it is the automatic fallback.
- The transfer runs in Rust over a direct connection (QUIC or TCP); no file bytes pass through the webview.
- Same pairing and approval, end-to-end encrypted with AES-256-GCM, same key exchange or an equally strong one.

75. T1: write `docs/native-transfer.md` (about two pages): QUIC or TCP and why, the protocol, security (keys, authentication, what an attacker on the network sees), when it is used, fallback (including mid-file), and how it is tested. No code.
    Done when: the doc covers all of those and says how it fits the security model in OVERNIGHT.md.
76. T2: Rust module for the encrypted record format: AES-256-GCM with hardware acceleration, unique nonces.
    Done when: `cargo test` shows round trips pass, and tampered, reordered, repeated and cut-short data is refused.
77. T3: key and handshake: derive a native-only key from the existing pairing (PAKE) key with its own label, hand it to Rust, and have both ends prove they hold it.
    Done when: TypeScript and Rust agree on a test vector, and a wrong key is refused in tests.
78. T4: listener and dialer: listen only while an approved transfer is waiting, and close afterwards. Tests bind to localhost, so no firewall prompt appears.
    Done when: `cargo test` connects on localhost, drops an unauthenticated connection and finds the port closed afterwards.
79. T5: stream one file with large buffers, hashing with BLAKE3; the file keeps a partial name until verified.
    Done when: `cargo test` sends 1 GB on localhost (skipped under 15 GB free), the hash matches and memory stays flat.
80. T6: safe destinations in Rust: clean the file name, refuse path escapes, never overwrite.
    Done when: unit tests with hostile names pass.
81. T7: engine benchmark on localhost (`npm run bench:native`), file to file with encryption, plus memory to memory. Tune buffers and the release settings for the crypto (`opt-level = "s"` now).
    Done when: file to file reaches at least 500 MB/s and both numbers are in the Done line; if the disk is the limit, the numbers show it.
82. T8: try parallel streams, for links up to 10 Gb.
    Done when: speeds with 1 and 4 streams are recorded, and parallel streams are kept only if they help.
83. T9: both ends say they can do native, and swap addresses and ports, only inside the existing encrypted channel and only after approval.
    Done when: unit tests show a browser peer is never offered it and no address is sent in the clear.
84. T10: Tauri commands to start, accept and report progress. File bytes never cross into the webview.
    Done when: command tests pass and the desktop build succeeds.
85. T11: get real file paths in the desktop app (native picker and drag-and-drop) behind a `platform/` adapter.
    Done when: unit tests cover the adapter and `test:quick` passes (browsers unchanged).
86. T12: use native in the send queue when both ends are the app, with the same progress display and route chip.
    Done when: unit tests cover the route choice for app-to-app, app-to-browser and browser-to-browser.
87. T13: pause, resume (from verified data) and cancel for native transfers.
    Done when: `cargo test` and unit tests cover all three, and cancel leaves no partial file.
88. T14: fall back to the existing path when native cannot connect within a few seconds.
    Done when: a test with the port blocked delivers the file the old way with no error shown.
89. T15: fall back when native fails mid-file (resume or restart, as the design says).
    Done when: a test cuts the connection halfway and the file still arrives and verifies.
90. T16: parity with the existing path: accept rules, receiving from the tray, save location, folders, receipts, queued sends and the bandwidth cap.
    Done when: each has a test on the native path.
91. T17: two copies of the built app on one PC send a file natively. Needs a test-only way past the single-instance lock, left out of release builds.
    Done when: a scripted run verifies the file, or what cannot be scripted is under Known issues as NEEDS HUMAN.
92. T18: benchmark app to app on localhost through the real app.
    Done when: at least 500 MB/s is recorded in the Done line.
93. T19: add `cargo test` to the `test:full` base stage and CI, add the commands to CLAUDE.md, and check the installer size.
    Done when: `npm run test:full -- base` passes and the installer is 12 MB or less.
94. T20: security review of the native code (handshake, nonces, listener exposure, paths, limits on what a peer can send).
    Done when: findings are fixed, or listed under Known issues as NEEDS HUMAN.
95. T21: update `docs/native-transfer.md`, `docs/architecture.md`, `TESTING.md` and `MORNING.md` to match what was built, with how to run the two-machine speed test and the Windows firewall prompt.
    Done when: all four describe the native path, and the two-machine test is under Known issues as NEEDS HUMAN.
96. T22: check: `test:full`, every stage once.
    Done when: all stages pass, or each failure is under Known issues.

FINISH

97. FINAL: run npm run test:full once, fix any failures, review Known issues, update README. Done when: test:full passes, Known issues lists only things that need a human decision. Then write ALL WORK COMPLETE at the top of PROGRESS.md and commit.

## Known issues
**Open (a step above handles each)**
- `test:full` 2026-12-07, `human`: "a host who closed the window can come back" expected "2 connected", stayed "Encrypted · 1 connected" for 30 s. It passed earlier the same day. (step 1)
- `test:full` 2026-12-07, `chromium-1`: "pausing a file stops the bytes" expected 0, received 1. Intermittent. (step 2)
- `test:quick` runs 4 browsers at once, so timing tests can fail there and pass on their one rerun alone. Seen: the pause test, `connect.spec.ts` relay-to-direct mid-file, `scene.spec.ts` device merge drag.
- Initial JS is 119.1 kB gzipped (budget 100). Room chunk is 88.8 kB (budget 90). (steps 3–4)
- With "Direct only" and no direct path, the other side only sees "isn't answering". (step 66)
- Safari database fallback: saving a large file loads it into memory. (step 67)
- 100 small files manage about 8 per second, not profiled. (step 68)
- Intermittent in firefox during P1–P3: `scene.spec.ts` drag, `notify.spec.ts`, `settings.spec.ts` names. (step 69)

**NEEDS HUMAN**
- NEEDS HUMAN: no real iPhone or Safari has been tried. Run Settings > Connection test on the iPhone and paste the report. 
  Do it later yourself; nothing to answer now
- NEEDS HUMAN: the setting on the owner's PC that blocked the direct link is unconfirmed. "Copy debug info" shows it.
  Later: click "Copy debug info" and paste it into a run
- NEEDS HUMAN: direct speed is 17–28 MB/s, not the 40 target; a bare data channel is no faster here. Accept, or test between two machines.
  Superseded by the NATIVE FAST TRANSFER milestone. Two-machine test later by me.
- NEEDS HUMAN: a 2 GB transfer keeps each page under 500 MB, but the whole browser reaches about 850 MB. Does the budget mean the page?
  Budget means per page. Accept.
- NEEDS HUMAN: TURN needs a Cloudflare key (maybe a payment method). Until then it is untested.
  Skip TURN for now, leave untested.
- NEEDS HUMAN: releasing needs a GitHub repository, the updater public key and `OWNER/REPO` in `tauri.conf.json`, a Cloudflare deploy and its secrets (`RELEASING.md`, `DEPLOY.md`). Deployed relay speed and free-plan use are unmeasured.
  Do it manually later; runs should not attempt it.
- NEEDS HUMAN: network tests by hand (eduroam, VPN, mobile data, hotspot).
  Do it later yourself
- NEEDS HUMAN: native transfer speed between two real machines (target 150 MB/s or more; 10 Gb if available). After milestone T.
