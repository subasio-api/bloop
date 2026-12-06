# Bloop run 2: morning summary

## What got done
All of R1–R11, plus R12 (this check).
- R1 Fixed file sending between tabs of one browser profile (separate device identity per tab, per-transfer storage names, clear errors with Retry).
- R2 No emoji anywhere (unit test guards it).
- R3 Fruit safety code (32 SVG fruits x 8 colours, always labelled) and the fiber-optic logo and orb avatars.
- R4 The room is a spatial scene with light rings, draggable orbs, saved positions, tap to select, merge by hold.
- R5 Drop a file on a person, drop anywhere, paste with Undo.
- R6 Empty-room state, first-visit hint, plain words, join accepts messy codes, `docs/screens.md`.
- R7 Per-person security panel, Verified shields, "They don't match" disconnects, host room lock, status header.
- R8 Code-split; faster loading; timing marks and a 3 s join test.
- R9 Decorate: 8 wallpapers, ring colours, 16 stickers, host style synced over the data channel.
- R10 Games: tic-tac-toe, rock paper scissors (commit-reveal), reaction race, doodle board.
- R11 Optional sounds (off by default), contrast check, full screenshot set.

## What is blocked
Nothing is blocked. One gap in R12: the pr-review-toolkit review could not run. The harness refused the skill and nobody was there to approve it, so I didn't launch the reviewers another way. I reviewed the diff against main by hand instead. I checked the signaling and lock code and searched for swallowed errors, and found no plaintext leaks. It was a lighter check than the specialised reviewers would give. Please run `/pr-review-toolkit:review-pr` on `overnight-2`.

## Test results
- `npm run lint`: clean.
- `npm run test`: 75 unit tests pass (13 files).
- `npm run build`: OK.
- Playwright, chromium and firefox, run twice: 91 passed, 11 skipped (the screenshot spec, which only runs under `npm run shots`) both times.
- `npm run desktop:build`: succeeded. It produced an MSI (3.44 MiB) and an NSIS installer (2.54 MiB) under `desktop/src-tauri/target/release/bundle/`.

## Bundle size
Initial JS is 110.5 kB gzipped (limit 150 kB). The room is a lazy chunk of about 101 kB. Games, the decor editor, offline pairing, QR scanner and confetti are separate lazy chunks.

## How to try it
`npm run dev` (stale servers on 8787/5173 can block it; if so, use `node scripts/e2e-alt-ports.mjs` for tests). Open the app in two browsers, create a room in one, then join from the other with the code or link. Screenshots are in `screenshots/`.

## Your manual test list
1. Two different browsers (for example Chrome and Firefox): create, join, chat, send a PDF both ways.
2. Phone: join by QR, orbs at least 56 px, chat drawer, send a photo.
3. iPhone Safari: join, file send, paste, sounds (off by default) and the PWA install.
4. Desktop app: launch the installer and confirm it opens, joins a room and sends a file.
5. eduroam, after deploy: check Direct versus Relay, and that join-to-connected feels fast.
6. Security: compare the fruit codes on both devices, press "They don't match" and confirm it disconnects, and lock the room and try to join from a third device.
7. Games and decor on a real network, with three or more devices.

## Risks
- While a room is locked, a member whose signaling drops can't reconnect (only the host can).
- Any connected member's `decor` message is accepted by guests (they are already authenticated by the PAKE).
- After a failed file, the sender waits for in-flight bytes to drain before the next offer, because chunks have no transfer id.
- The plain `npx playwright test` can hang if stale dev servers hold the default ports. Use the alt-ports script.
- Not yet tested on real iOS Safari or over a restrictive network.
