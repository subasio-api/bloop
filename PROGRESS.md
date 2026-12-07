# Bloop run 4 progress

## Done
- Runs 1–3 (branch `overnight-3`): A1–A14. A15 (updates) is written but unverified.
- P1: `npm run e2e:human` (real Edge and Brave). Cause of the failures: everything, including "Allow?", needed the direct link, and the relay never started without it.
- P2: connects over the encrypted relay first, then moves to direct and back; waiting screen and Allow banner; host and approval survive reloads.
- P3: Safari storage fallbacks and Settings > Connection test > "Run a full self-test".
- P4: `npm run bench`, encryption in a worker, 256 KB chunks, 4 files at once, 2 GB verified.
- P5: Ctrl+C stops everything; `npm run stop`, `check:dev`, `clean:temp`; specs remove their temp folders.
- Last checked 2026-12-07: lint, 218 unit tests, build, `check:dev`, `e2e:human` 13/13, `chat-files` + `sound` specs in chromium and firefox 16/16.
- Full P1–P4 notes (root causes, evidence, speed tables): `git show 2ad748e:PROGRESS.md`.

## In progress

## Next
Q1 (lean, modular; behaviour unchanged, no edits to test assertions):
1. Add `npm run budget` for initial JS, room chunk and CSS (it will fail on initial JS until step 2).
2. Lazy-load what the first screen doesn't need until initial JS is 100 kB gzipped or less.
3. Move the `Peer` class out of `web/src/mesh.ts` into `transport/`.
4. Split that `Peer` module (handshake, channel messages, file waits) to about 300 lines each.
5. Move sending out of `mesh.ts` into `transfer/`.
6. Move receiving out of `mesh.ts` into `transfer/`.
7. Move the door (hold, knock, allow, deny, reject) out of `mesh.ts`.
8. Move the desks out of `web/src/ui/People.tsx`.
9. Move the menus and badges out of `People.tsx`.
10. Split `Room.tsx` and `store.ts`.
11. Split `gameCtl.ts`, `Games.tsx`, `Settings.tsx` and the decor `Editor.tsx`.
12. Move browser, desktop and iOS checks into `platform/`.
13. Remove dead code and unused dependencies (`npx knip`).
14. Add first-screen timing to `budget`.
15. Add the long-session memory test.
16. Write `docs/architecture.md` (module map, a reason for each dependency).
17. Q1 check: chromium + firefox once, then `e2e:human` 3 times, each run in the foreground.

After Q1:
18. Split N1 (OVERNIGHT.md) into steps of under 30 minutes and list them here. Do the same later for N2–N5, A15-finish, B1–B6, C1–C3, F1 and F2, in that order.

## Known issues
No suite failed or hung on 2026-12-07. Not run that day: the full chromium + firefox suite, WebKit, `e2e:real`, `bench`.

**Instructions and tooling**
- OVERNIGHT.md "How to run" (used by `overnight.ps1`) still expects the old task table and the full suites after every task. This conflicts with the Working and Testing rules at its end. Owner to decide.
- `overnight.ps1` only stops processes whose program file is inside this folder, so Node servers survive it. `npm run stop` ends them.
- The Playwright config reuses whatever is already on ports 8787 and 5173. Run `npm run stop` first.
- `check:dev` has only been run on Windows.
- Intermittent in firefox during P1–P3, passing when rerun alone: `scene.spec.ts` device drag, `notify.spec.ts`, `settings.spec.ts` "names reach the others at once".

**Product**
- No real iPhone or Safari tried; the iPhone failure is unreproduced. Owner: run the self-test on the iPhone and paste the report.
- The setting on the owner's PC that blocked the direct link is unconfirmed. "Copy debug info" shows it.
- Initial JS is 119.1 kB gzipped (budget 100). Room chunk is 88.8 kB (budget 90).
- Direct speed is about 17–28 MB/s (target 40); a bare data channel is no faster here. 100 small files manage about 8 per second (not profiled).
- A 2 GB transfer keeps each page under 500 MB, but the whole browser reaches about 850 MB.
- "Ask before receiving files" is still off by default (N5).
- TURN is not configured, so untested. Deployed relay speed and free-plan use are unmeasured.
- With "Direct only" and no direct path, the other side only sees "isn't answering".
- Safari database fallback: saving a large file loads it into memory.
