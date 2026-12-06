# Bloop run 2 progress

Baseline: run 1 (T1–T12) merged into main. Run 1's notes are in git history.

| Task | Status | Notes |
|---|---|---|
| R1 Fix file sending (PDF, same-browser tabs) | DONE | Cause: tabs of one profile shared one device key, and OPFS names were `senderKey-contentHash`, so a second transfer of the same content (e.g. sending a PDF back) found a "complete" file, resumed at full size and hung silently. Fix: Web Lock gives only the first tab the stored identity (others get a session identity); OPFS names are now `ownKey-senderKey-offerId`; every send/receive/save failure shows "Couldn’t send X: reason. Try again" with Retry on both sides (receiver Retry asks the sender to resend). New `e2e/same-browser.spec.ts` (8 tests: picker, drag-drop, paste, unicode name, 0 byte, 120 MB, forced failure with sender Retry and receiver Retry) passes on chromium and firefox. |
| R2 Remove every emoji | DONE | Only two places had emoji: the 256-emoji table (deleted) and the Direct/Relay badge (now lucide Zap/Globe). Safety code is now 4 text tokens (8 colours x 32 fruits, `lib/fruit.ts`, e.g. "Blue Kiwi") as a stand-in; R3 adds the SVG fruits. New `noEmoji.test.ts` scans web/src, index.html, manifest, shared/src. Existing PNG screenshots still show old emoji until R11 regenerates them. |
| R3 Fruit safety code + fiber-optic identity | DONE | 32 original SVG fruits (`ui/Fruit.tsx`) in 8 colours, always labelled ("Blue Kiwi"); `SafetyCode` replaces the text list. New fiber-optic mark (`LogoMark`), `Orb` avatars (glowing orb, strands, lucide device icon) replace the blob mascot. `scripts/make-icons.mjs` regenerates favicon, wordmark.svg, PWA PNGs and (with `tauri icon`) the desktop icons; manifest theme colour is now #0f0c29. `fruit.test.ts` covers 256 distinct tokens and determinism; e2e compares the four fruit labels on both devices. Full chromium+firefox suite passes. Screenshots regenerated (light/dark) via `node scripts/e2e-alt-ports.mjs shots --project=chromium`. Desktop app not rebuilt (R12). |
| R4 Spatial room | DONE | Room is a scene: you at the bottom with 3 elliptical light rings, others float as orbs (front ring bigger). Geometry and collision-free placement in `lib/scene.ts` (unit tested, 10 people fit at 360/800/1200 px; phone scene grows taller with more people). Drag moves an orb between rings and saves `{ring,t}` per first device key (new `layout` pref); Tidy up clears it. Tap picks/unpicks; hold an orb 400 ms over another to merge (passing over only moves). `...` menu has Rename/Merge with/Split; a merged person has a count chip that fans out device orbs. New arrivals fly in along a light strand. Lock button on each orb opens a small panel with the fruit code (moved there from the card; R7 extends it). `e2e/scene.spec.ts`: front-row persistence across reload, back ring, tap select, merge by hold. Existing room tests updated for the new menus. Not done yet: phone chat drawer unchanged (already a drawer); R6 empty-room state. |
| R5 Drop on a person, drop anywhere | | |
| R6 Zero learning curve | | |
| R7 Feels secure | | |
| R8 Make it fast | | |
| R9 Decorate the room | | |
| R10 Minigames | | |
| R11 Polish pass | | |
| R12 Final check + MORNING.md | | |

## Run log

- R1: the default ports 8787/5173 were held by stale dev servers from an earlier session (the signal one accepted TCP but never finished a WebSocket handshake, and Vite's project lock was held by PID 23072). I didn't kill them. Playwright and Vite now read `SIGNAL_PORT` and `E2E_WEB_PORT` (defaults unchanged), and `node scripts/e2e-alt-ports.mjs <args>` runs the suite on 8788/5174 with `--bypass-lock`. If the plain `npx playwright test` hangs on "Connecting to the room…", stop the stale `wrangler`/`vite` processes or use that script.
- R1 known limit: after a failed file, the sender waits for in-flight bytes to drain (plus 300 ms) before the next offer, because chunks aren't tagged with a transfer id. Tagging chunks would remove that wait.
- R1: the Firefox paste test attaches `clipboardData` directly, because Firefox empties it on a constructed ClipboardEvent.
