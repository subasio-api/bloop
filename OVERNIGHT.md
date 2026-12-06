# Bloop: run 2 (room, fruit codes, games, fixes)

You are running unattended. Nobody can answer questions until the owner returns.
Run 1 is finished and merged (see git history for its OVERNIGHT.md, PROGRESS.md and MORNING.md). The app works: rooms, PAKE, chat, text, offline pairing, light/dark themes.

## How to run (read this every time)

1. Read this file, then `PROGRESS.md`.
2. Pick the **first task below that isn't marked DONE or BLOCKED** in `PROGRESS.md`. Do only that task.
3. Do the task, then run its **Check**. Fix failures until it passes. Never weaken or delete a test to make it pass.
4. Run `npm run lint`, `npm run test`, `npm run build` and `npx playwright test --project=chromium --project=firefox`, so earlier work doesn't break.
5. Commit on the `overnight-2` branch with a clear message (e.g. `R4: spatial room`). Never push. Never commit secrets, `.dev.vars`, `*.local` env files, certificates, `node_modules` or `overnight-log.txt`.
6. Update `PROGRESS.md`: `DONE` with 1–3 lines of notes, or `BLOCKED: <reason>`. Then stop.
7. When every task is DONE or BLOCKED, do R12, then put `ALL DONE` on the last line of `PROGRESS.md`.

Rules:
- Don't deploy, push, log in, create accounts, or wait for answers. Make the sensible choice and note it.
- **Security model is fixed:** the server sees only the nameplate, PAKE runs before SDP, the secret stays in the `#` fragment, and nothing in plaintext goes through signaling. That includes games and decorations: every new message type goes over the encrypted data channel. Extend the e2e "never through the server" assertion to cover them.
- **Design skills:** you may read and apply the **impeccable**, **ui-ux-pro-max** and **emil** skills (emil first for motion), but never stop for their questions. Decide and note it. In R12, use **pr-review-toolkit**.
- **Product feel, every task:** fast, clearly secure, fun, and zero learning curve. A first-time user should understand each screen in 3 seconds without reading instructions. One primary action per screen.
- If a task needs more than one run, commit a solid chunk, write exactly where you stopped under the task in PROGRESS.md, and leave it unmarked.

---

## Tasks

### R1: Fix file sending (a PDF failed)
The owner opened the app in two **incognito windows of the same browser**. Chat and text worked, but **sending a PDF failed**. The e2e tests pass because each test peer uses its own browser context (separate storage). Two windows or tabs of one profile, including one incognito session, **share** localStorage, IndexedDB and OPFS.

1. Reproduce it first. Add an e2e test with **two pages in the same browser context**, sending a real PDF fixture (generate a small valid PDF), through each of: the file picker, drag-and-drop onto the drop box, and paste. Also test a filename with spaces and unicode, a 0-byte file and a 120 MB file.
2. Likely causes to check: both tabs using the same device identity or key, OPFS name clashes, `createSyncAccessHandle` exclusive locks, startup cleanup deleting another tab's in-progress files, MIME or `accept` filters in react-dropzone, and Save/download failing for `application/pdf`.
3. Fix the root cause:
   - Each tab must behave as a separate device. Use Web Locks or BroadcastChannel to detect a second tab holding the stored identity, and give that tab its own session identity.
   - Namespace OPFS files per tab and transfer, and never delete files another tab owns.
4. **Never fail silently.** Any send or receive failure shows a clear message on both sides ("Couldn't send report.pdf: <plain reason>. Try again") with a Retry button.

**Check:** the new same-context tests pass on chromium and firefox, including the PDF, drag-drop, paste, unicode, 0-byte and 120 MB cases, plus a forced-failure test that shows the error message and recovers with Retry.

### R2: Remove every emoji
Remove all emoji from the product: UI text, badges (the Direct/Relay lightning and globe), the safety code, the logo, avatars, toasts, the manifest, page titles and README screenshots and captions. Use **lucide-react** icons or original SVG instead. Delete the 256-emoji table.
Add a unit test that scans `web/src`, `web/index.html`, `web/public/*.webmanifest` and `shared/src` for any `\p{Extended_Pictographic}` character and fails if it finds one. Exclude the test file itself.
**Check:** the emoji scan test passes, and screenshots show no emoji anywhere.

### R3: Fruit safety code + fiber-optic identity
**Safety code (replaces the emojis):**
- Same derivation as now: BLAKE3(PAKE key ‖ both DTLS fingerprints, sorted). Map 4 bytes to **4 fruit tokens**, each one of **32 fruits × 8 colours = 256 tokens**, so the security stays at 32 bits.
- Draw 32 original flat SVG fruits/produce in a consistent style: apple, pear, cherry, banana, grape, lemon, orange, strawberry, watermelon, pineapple, kiwi, peach, plum, coconut, mango, blueberry, lime, fig, pomegranate, raspberry, apricot, papaya, avocado, melon, dragonfruit, lychee, passionfruit, starfruit, persimmon, blackberry, cranberry, guava.
- Use 8 easy-to-name colours: red, orange, yellow, green, teal, blue, purple, pink.
- Always show a text label under each token ("Blue Kiwi"), so it works for colour-blind users and can be read aloud.
- Update the e2e emoji-matching test to compare fruit codes.

**Identity (logo and avatars, no faces):**
- New Bloop mark: glowing **fiber-optic strands** that converge into a bright dot. Make it an SVG wordmark plus an icon, and regenerate the PWA icons, favicon, theme colour and desktop app icon.
- Device avatars become **glowing fiber-optic orbs** in the device's colour, with soft light strands and a lucide device icon (laptop, phone, monitor, tablet) in the centre.

**Check:** unit tests show the mapping is deterministic and covers all 256 tokens. Both devices show identical fruit codes in e2e. Screenshots show the new mark and orbs in both themes.

### R4: The room as a real space (PairDrop-style, more fun)
Replace the card row with a **spatial room scene**:
- **You** sit at the bottom centre as your orb, with soft concentric **light rings** (fiber-optic glow) radiating out. Everyone else floats as orbs placed around the rings, with their name and a small connection badge (Direct/Relay icon and a lock).
- **Arrange people:**
  - Drag an orb to move it **closer (front row)** or **further back**. The front row is for people you send to most, and is bigger and easier to hit.
  - Positions are saved locally per device public key and restored when they rejoin.
  - A "Tidy up" button auto-arranges everyone.
- **Selecting:** tap an orb to select or deselect it as a send target (glowing ring when selected). Keep Select all / Clear. A merged person is one orb, and tapping its small expand chip fans out its device orbs.
- **Rename/merge** stay available from a small menu on each orb, and drag-orb-onto-orb still merges. Make "move" and "merge" drags clearly different (for example, a merge target highlights after hovering 400 ms).
- New arrivals fly in along a light strand, with a short pop and their colour.
- **Phones:** the same scene scales down. Orbs stay at least 56px, and chat stays a swipe-up drawer.
- Keep the drop box/composer below the scene, and chat on the side.

**Check:** e2e tests with 3 peers: drag to the front row, reload and rejoin, and the position is kept. Tap selects. Expanding a merged person works. Merge by drag still works. Desktop and phone screenshots in both themes look clean, with no overlaps.

### R5: Drop on a person, drop anywhere
- Drag a file **onto an orb** to send it to just that person or device right away. The orb swells, and a light beam travels from you to them during the transfer, with a progress ring around their orb.
- Drag a file **anywhere in the window** to show a full-screen "Drop to send to N selected" overlay.
- Paste anywhere sends to the current selection, after a one-line confirm toast with Undo (3 seconds).

**Check:** e2e tests for drop-on-orb (only that device receives it), window-wide drop and paste with undo.

### R6: Zero learning curve
- **Empty room:** a big, friendly state: "Share this code to bring someone in", with the code tiles, Copy link and QR. Nothing else competes with it.
- **First visit only:** a 3-step hint (one line each, dismissible, never shown again): "Share the code", "Tap someone to pick them", "Drop a file or type to send".
- **Plain words:** rename "This session" to "Sent and received". Turn technical messages into plain ones.
- **Disabled Send:** show why ("Pick someone first" or "Add a file or message").
- **Join screen:** accepts a pasted link or code in any format (spaces, dashes, capitals) and joins on Enter.
- Every button has a visible label or tooltip. Keyboard: Enter sends, Esc closes dialogs, and you can tab through everything.
- Add a `docs/screens.md` listing each screen with its single primary action.

**Check:** e2e tests for the first-visit hint (shown once), join with a messy pasted code, and the disabled Send reason. Screenshots reviewed.

### R7: Feels secure (and is)
- **Per-person security panel** (tap the lock on an orb): "End-to-end encrypted", "Direct" or "Through relay (still encrypted)", and the 4-fruit safety code, with **"They match"** and **"They don't match"** buttons.
  - "They match" marks that device **Verified** (saved locally per device key) and shows a shield on its orb.
  - "They don't match" disconnects that device immediately and shows a plain warning.
- **Host lock:** the room creator can **lock the room** so no new devices can join. Do it in the Durable Object with a creator token issued at room creation (only the token holder can lock or unlock). Joiners see "This room is locked".
- A small header status: a lock icon plus "Encrypted · 3 connected".

**Check:** e2e tests: verify persists after reload, mismatch disconnects, a locked room refuses a new joiner, and a non-host can't lock. Signal unit tests cover the lock token.

### R8: Make it fast
- **Code-split:** lazy-load the games, decor editor, QR scanner, offline pairing, confetti and desktop-only code. Target **initial JS under 150 kB gzipped**, and print a size report in the build.
- **Fonts:** precache only the Latin subsets (drop the Cyrillic and Vietnamese files from the precache).
- Start loading the PAKE wasm as soon as the user is on the Join or Create screen.
- Add timing marks: page load to room shown, join to connected, and transfer throughput. Log them in dev, and add an e2e test that fails if join-to-connected takes over 3 s locally.

**Check:** the build report shows initial JS under 150 kB gzipped, and the timing test passes.

### R9: Decorate the room
- A **Decorate** button opens a small editor. It's lazy-loaded and never blocks sending.
- **Wallpapers:** 8 original CSS/SVG scenes behind the room: space, sunset, ocean, neon grid, forest, cloud sky, retro arcade, paper craft. Each works in light and dark.
- **Ring colour:** choose the colour of the light rings.
- **Stickers and props:** 16 original SVG items (plant, lamp, rug, poster, beanbag, arcade cabinet, disco ball, bookshelf, fairy lights, cactus, record player, fish tank, neon sign that says "bloop", balloon, pizza box, trophy). Drag them into the scene, then resize, rotate or delete them. They sit behind the orbs and never block taps on orbs.
- The **host's room style syncs to everyone** over the encrypted data channel. Each user's own style is saved locally and used whenever they host.
- Add a "Reduce decorations" option, which also turns on automatically with `prefers-reduced-motion`.

**Check:** e2e tests: the host places a sticker and changes the wallpaper, and the guest sees both. The decor survives the host reloading. Taps on orbs still work over stickers. The decor message goes only through the data channel (no server). Screenshots.

### R10: Minigames
- A **Games** button opens a menu (lazy-loaded). You **challenge** someone (they get an Accept/Decline popup), or start a room-wide game.
- **Tic-tac-toe** (2 players).
- **Rock paper scissors** (2 players), cheat-proof with commit-reveal: each player sends BLAKE3(move‖salt) first, then reveals.
- **Reaction race** (2–8 players): everyone waits for the room to glow, then taps. The host picks a random delay, sends a commitment and reveals it afterwards. Each device measures its own reaction time, and false starts lose.
- **Doodle board** (everyone): a shared canvas with colours and an eraser, synced as strokes.
- All game state goes over the encrypted data channel as a separate `game` message type. Scores show as small badges in the room. Leaving or disconnecting mid-game ends that game cleanly.

**Check:** unit tests for the game rules (tic-tac-toe wins and draws, RPS commit-reveal rejects a changed move). e2e tests: a full tic-tac-toe game between 2 peers, an RPS round, a reaction race with 3 peers, and doodle strokes reaching a second peer. Game messages never go through the server.

### R11: Polish pass
- Snappy motion everywhere (emil skill). Optional soft sounds (join, send, receive, win) with a mute toggle, off by default on first visit. Respect `prefers-reduced-motion`.
- Re-run `npm run contrast`, adding any new colours, for both themes.
- Update `npm run shots` to capture: home, join, empty room, room with 3 peers, a merged person expanded, a transfer in progress, the security panel, the decor editor, each game, and chat. Desktop and phone, light and dark. Review **every** screenshot and fix overlaps, clutter, unclear hierarchy and anything that needs explaining.

**Check:** the contrast script passes. Screenshots have been regenerated and reviewed, with fixes noted in PROGRESS.md.

### R12: Final check and summary
Run `npm run lint`, `npm run test`, `npm run build` (with the size report) and the full Playwright suite on all browsers, twice. Run the **pr-review-toolkit** reviewers on everything since `main`, and fix real issues. Rebuild the desktop app (`npm run desktop:build`).
Write `MORNING.md` in plain language: what got done, what's blocked, test results, the bundle size, how to try it, the owner's manual test list (two different browsers, phone, iPhone Safari, desktop app launch, eduroam after deploy), and risks. Then put `ALL DONE` as the last line of `PROGRESS.md`.
