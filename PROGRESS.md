# Bloop run 4 progress

Baseline: run 3 on branch overnight-3 (A1–A14 DONE, A15 code written but unverified). Run 3's notes are in git history.

| Task | Status | Notes |
|---|---|---|
| P1 "As a person" suite + real root cause | DONE | `npm run e2e:human` (Brave + Edge, default settings). Both screenshots reproduced; root causes below. "Copy debug info" now has a connection report. |
| P2 Always connects (relay first, then direct) | DONE | Every session starts on the encrypted relay and moves to direct when it can, and back if it drops, mid-file too. Waiting screen, Allow banner, approval survives reloads. `e2e:human` 9/9, and the full flow 20/20 in a row. |
| P3 iPhone/Safari + self-test | DONE | Settings > Connection test > "Run a full self-test": pass/fail per step with Copy report. Passes in Edge and Brave in `e2e:human`. Received files now work without OPFS. Not tried on a real iPhone. |
| P4 Fast, unlimited files | DONE | `npm run bench`, speed and CPU work, up to 4 files at once, 2 GB verified. 40 MB/s not reached: the browser is the limit (below). |
| P5 Dev tools behave (Ctrl+C, stop, clean) | | |
| Q1 Lean, modular foundation + budgets | | |
| N1 Vibrant fiber-optic look | | |
| N2 Room fixes from screenshots | | |
| N3 People you know, presence, offline queue | | |
| N4 Tray app | | |
| N5 Accept rules | | |
| A15-finish Updates verified | | |
| B1 Lines, upgrades, achievements | | |
| B2 Web Push | | |
| B3 Sending extras | | |
| B4 Privacy tools | | |
| B5 Everyday settings | | |
| B6 Encrypted export (.bloop) | | |
| C1 Desktop LAN mode | | |
| C2 Bluetooth (experimental) | | |
| C3 Guest pass | | |
| F1 Polish pass | | |
| F2 Final check + MORNING.md | | |

## P1: why it fails on real devices

**In plain words:** bloop does everything, including asking the host "Allow?", over the direct browser-to-browser link. If that link can't be made, nothing happens at all, and the backup relay never starts.

1. **The relay waits for a signal that never comes.** It only starts when WebRTC reports `failed`. A browser that isn't allowed to use UDP finds no addresses of its own, so WebRTC stays at `new` for ever. After 20 s a timer shows "Can't reach this device", but starts nothing.
2. **The Allow prompt is behind the same link.** The host is only asked after the other device has said hello over the direct link (or the relay). No link means no prompt, "1 connected" and "To: nobody here yet" on both sides.
3. **A host who closes the window loses the room.** The host's token lives in that tab only. Reopening the link makes the host an ordinary newcomer, "waiting to be let in", with nobody able to let them in. (Not one of the screenshots; found while looking.)

**Evidence** (`e2e/human/failures.spec.ts`, Brave host, Edge guest with the browser setting "WebRTC IP handling: disable non-proxied UDP"):
- At 5 s both screens: "Encrypted · 1 connected", "To: nobody here yet", no Allow/Deny on the host.
- Guest report: `local candidates: none`, `remote candidates: 2× mDNS/udp, 2× srflx/udp`, `connection new, ice new, gathering complete, dtls new`.
- Host report: `local candidates: 2× mDNS/udp, 2× srflx/udp`, `remote candidates: none`.
- Both: `relay: not tried: it only starts if WebRTC reports "failed" (now "new")`. At 20 s: "Can't reach this device" with Retry. The ICE restart at 8 s changed nothing.
- Reopened host: `role: guest, waiting to be let in`, `peers: none`.

**What did NOT reproduce:** with brand-new profiles and default settings, Brave↔Edge connected every time (pair `host to host`), on `npm run dev` and on the `dev:phone` LAN HTTPS address, both ways round, with a 20 MB PDF and chat each way. So the owner's own browsers or PC differ in a way that stops the direct link. Likely candidates, **not confirmed**: a WebRTC privacy setting or extension, a VPN, or the firewall blocking mDNS. The UDP setting above stands in for all of them: the app's reaction is the same. "Copy debug info" on the stuck card now shows which it is.

**Other suspects, checked:** busy ports (dev picks free ones and the proxy follows), the CSP (built app only, not dev) and mDNS handling (candidates are passed through) are not the cause. Test-only settings did hide it: no test had a direct link that fails without the forced-relay switch.

**Not tried:** a real iPhone (none here; Playwright's WebKit on Windows has no WebRTC), a VPN, firewall changes, Chrome (not installed). The iPhone failure is unreproduced; causes 1 and 2 apply to it, and Wi-Fi or firewall blocking is also possible.

**For P2:** in `failures.spec.ts`, both tests are marked `test.fail()`. They turn red when fixed: remove the mark then. Also seen: a guest's approval is tied to a per-page-load id, so a guest reload needs approving again (from reading the code).

## P2: what changed

- **Routes** (`web/src/transport/`): `link.ts` holds relay and direct in one session, `direct.ts` is the WebRTC side, `seat.ts` keeps a tab's place across reloads. A browser without WebRTC now connects over the relay (checked in Playwright WebKit).
- **"Can't reach"** only appears when the bloop server itself doesn't answer. A device that stays silent is described as not answering.
- **Joining:** the host stays host after closing and reopening the window. A newcomer is told if the host isn't there, and the room now waits for them instead of saying "no room".
- **Tests changed on purpose**, because they described the old behaviour: the 20 s "Can't reach" test in `connect.spec.ts` (now three tests: relay, fallback mid-file, server down), the WebKit "no WebRTC" test (it looked for text the app didn't have), and the two `test.fail()` cases in `human/failures.spec.ts`.

**Known limits:**
- Relay speed is not measured, and the server writes its idle alarm on every relayed frame. Both for P4.
- Every session now sends a little through the server before going direct, and all of it where no direct path exists. That counts against the free plan.
- TURN is not configured here, so its UDP/TCP/TLS ladder is untested.
- With "Direct only" on one side and no direct path, the other side only sees "isn't answering".
- No iPhone tried (P3).

## P3: iPhone and Safari

- **Found:** in WebKit without OPFS (Playwright's behaves like a private Safari window), received files never arrived. The app now stores them in OPFS, else the browser database (raw bytes if it refuses Blobs), else memory (up to 256 MB) (`web/src/platform/stores/`).
- **Also fixed:** a share sheet that refuses now falls back to a download instead of doing nothing; older iPhones' prefixed audio context; Safari not returning focus after replaying the introduction.
- **Self-test** (`web/src/selftest/`): server, key exchange, storage, 5 MB over the relay, direct link, 5 MB direct, sound. Hashes are checked.
- **Decided:** both ends of the self-test run in the same page, each with its own socket to a private room, instead of a server echo or a second tab. It needs no server code, one tap, and can test the direct link too. So "direct" proves this browser can make one, not that another device is reachable.
- **For the owner, on the iPhone:** Settings > Open connection test > Run a full self-test > Copy report.

**Known limits:**
- No real iPhone or Safari tried. The share sheet is only unit tested.
- In the database fallback with raw bytes, saving a large file loads it into memory.

## P4: speed

`npm run bench`, Edge to Brave on this PC, 200 MB, `npm run dev`. CPU is both browsers' total for the transfer.

| | before | after |
|---|---|---|
| Direct | 17.1 MB/s (a second run: 15.5) | 16.5 MB/s |
| Relay | 19.8 MB/s | 21.5 MB/s |
| CPU, direct (sender / receiver) | 29.2 / 27.7 s | 25.8 / 22.5 s |
| 2 GB direct | not measured | 20.9 MB/s, hash verified, peak page memory 399 MB sending, 264 MB receiving |

**Why not 40 MB/s:** a bare data channel with none of bloop's code (`e2e/bench/raw.spec.ts`) manages 17–29 MB/s here, usually about 19. Several channels or connections don't raise it. In the 2 GB send, the sender's browser network process was busy 90 s of 98 s, so the likely limit is the browser sending WebRTC's small UDP packets. bloop is at that ceiling. Not tried between two machines.

**Relay limit:** measured on the local Worker only, with the test tool watching every frame (which costs browser CPU). The deployed Worker's speed and the free plan's allowance under heavy use are unmeasured.

**Changed:** chunks up to 256 KB (relay 252 KB, was 192); encryption in a worker (`web/src/transfer/`); the storage worker decrypts as it writes; progress redraws at most every 150 ms; the server resets its idle alarm once a minute during relaying instead of on every frame. A self-test message that came out 1 byte too big at 256 KB was caught and fixed.

**Several files at once (chunk 2):** up to 4 per device over the one data channel, told apart by each attempt's tag (`transfer/sendQueue.ts`, `transfer/inbound.ts`). The device card shows, and Cancel stops, the oldest unfinished file.

| 100 files of 100 KB | one at a time | 4 at once |
|---|---|---|
| Direct | 15.6 s | 12.8 s |
| Relay | 17.7 s | 14.8 s |

Still only about 8 files/s. Not profiled: files are hashed one by one before queuing, and each has its own offer and accept. "One at a time" is today's code with the limit set to 1.

Latest runs: 200 MB direct 17.9 MB/s, relay 20.4; 2 GB 28.0 MB/s, peak page memory 387 MB sending, 235 MB receiving. The **whole** browser peaked at 856 / 612 MB, so the 500 MB budget is met per page only.

**Also seen:** "Ask before receiving files" is still off by default; the owner decision (on for others) is N5.

## Run log
- P4 chunk 2: lint, 212 unit tests, build OK. Chromium + firefox: 228 passed, 12 skipped, 0 failed. WebKit: 32 passed, 88 skipped. `e2e:human` 13/13. Initial JS 119.1 kB (budget 100), room chunk 88.8 kB (budget 90).
- Something holds ports 8787 and 8788 on this PC, and 8787 does not serve the app: likely leftover Workers from an interrupted run (not inspected or stopped). The first full suite run reused 8787 and failed widely; the rerun used `E2E_WEB_PORT=5190 SIGNAL_PORT=8799`.
- P4 chunk 1: lint, 204 unit tests, build OK. Chromium + firefox: 222 passed, 12 skipped, 0 failed (before `no-webrtc.spec.ts` was added; it passes in chromium, firefox and WebKit). WebKit: 31 passed, 86 skipped. `e2e:human` 13/13.
- P4 sizes: initial JS 119.1 kB gzipped (budget 100), room chunk 88.4 kB (budget 90), cipher worker 2.3 kB.
- `chunkSize` unit test now expects 256 KB instead of 64 KB (the task asks for it).
- P3: lint, 200 unit tests, build OK. Chromium + firefox: 221 passed, 12 skipped, 1 failed: firefox `scene.spec.ts` device drag (the intermittent seen in P2; then 4/4 alone). WebKit: 31 passed, 86 skipped. `e2e:human` 12/12.
- P3: `fits.spec.ts` never closed its browser contexts, which hung one WebKit case. Now closes them (assertions unchanged).
- P3 sizes: initial JS 119.0 kB gzipped (budget 100), room chunk 88.2 kB (budget 90; down from 98.1 partly because shared code now sits in its own small chunks), self-test 2.8 kB, loaded only when run.
- P2: lint, 185 unit tests, build OK. Chromium + firefox: 214 passed, 12 skipped, 0 failed. `e2e:human` 9/9.
- P2 sizes: initial JS 119.0 kB gzipped (budget 100), room chunk 98.1 kB (budget 90). Both over; for Q1.
- Seen once during P2: firefox `notify.spec.ts` (second device never appeared) and `scene.spec.ts` device drag. Both passed 4/4 alone and in the final full run, and 40 fresh firefox pairs all connected. Likely but unproven for the first: the test opens the link before the new room has reached the server.
- P1: lint, 180 unit tests, build OK. `e2e:human` 6/6 (two of them expected failures). Chromium + firefox: 209 passed, 12 skipped, 1 failed: firefox `settings.spec.ts` "names reach the others at once" (second device never appeared); it then passed 10/10 alone. Intermittent, watch it in P2.
- Initial JS is 118.9 kB gzipped, over the new 100 kB budget (the build's own limit is still 150). For Q1.
- Older specs leave temp folders (`bloop-ask-*`, `-cancel-*`, `-pause-*`, `-scancel-*`, `-sound-*`; 162 at the end of P1). For P5. `e2e:human` leaves none.
