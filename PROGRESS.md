# Bloop run 4 progress

Baseline: run 3 on branch overnight-3 (A1–A14 DONE, A15 code written but unverified). Run 3's notes are in git history.

| Task | Status | Notes |
|---|---|---|
| P1 "As a person" suite + real root cause | DONE | `npm run e2e:human` (Brave + Edge, default settings). Both screenshots reproduced; root causes below. "Copy debug info" now has a connection report. |
| P2 Always connects (relay first, then direct) | | |
| P3 iPhone/Safari + self-test | | |
| P4 Fast, unlimited files | | |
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

## Run log
- P1: lint, 180 unit tests, build OK. `e2e:human` 6/6 (two of them expected failures). Chromium + firefox: 209 passed, 12 skipped, 1 failed: firefox `settings.spec.ts` "names reach the others at once" (second device never appeared); it then passed 10/10 alone. Intermittent, watch it in P2.
- Initial JS is 118.9 kB gzipped, over the new 100 kB budget (the build's own limit is still 150). For Q1.
- Older specs leave temp folders (`bloop-ask-*`, `-cancel-*`, `-pause-*`, `-scancel-*`, `-sound-*`; 162 at the end of P1). For P5. `e2e:human` leaves none.
