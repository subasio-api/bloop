# Bloop: run 4 (it must connect, every time) + tray app, presence, offline queue, vibrant look

You are running unattended, possibly across several sessions. Nobody can answer questions until the owner returns.
History: runs 1–3 are on branch `overnight-3` and in git history (run 3 notes: `git show HEAD~1:PROGRESS.md`, or the old PROGRESS.md in git). Spec: `docs/BLOOP_FINAL_PLAN.md`. **This file decides the order and wins over the spec.** `docs/connectivity.md` is the source of truth for connectivity, over both.

## Why this run exists
Every automated test passes, but **on the owner's real devices bloop does not work**:
- Two browsers (Brave + Edge) **on the same Windows PC**, created and joined through the UI with `npm run dev`:
  - In one room, both windows showed "Encrypted · 1 connected" and "To: nobody here yet". The joiner never appeared, and the host saw no Allow/Deny prompt.
  - In another room, the joiner showed "Connecting…" and then "Can't reach this device. Your network may be blocking direct connections…" with Retry. The encrypted relay fallback never took over.
- iPhone Safari to the PC (`npm run dev:phone`) also doesn't connect.

Two browsers on one PC failing means **the app is broken in real conditions, not the network**. The test suite hides this, because it runs under special conditions:
- mDNS host-candidate hiding is disabled.
- Ephemeral contexts.
- The `bloop-test-autoallow` flag, storageState shortcuts, and the forced-relay switch.

**The core promise: always connect, and send unlimited files at the highest possible speed, end-to-end encrypted.** Nothing else matters until that's true in real browsers, used the way a person uses them.

## How to run (read this every time)
Follow the **Working rules**, **Testing rules**, **Efficiency rules** and **Quality rules** at the end of this file. `CLAUDE.md` has the commands and folder map; `PROGRESS.md` says what is next.

When every item under "Next" is finished, write `ALL WORK COMPLETE` at the top of `PROGRESS.md` and commit. `overnight.ps1` stops when it sees that in the first lines.

## Fixed rules
- Commit on `overnight-4`. Never push. Never commit secrets, keys, `.dev.vars`, `*.local` env files, certificates, `node_modules`, logs or test output.
- Never weaken or delete a test to make it pass. Anything that touches connecting, sending or UI must also hold in the "as a person" suite (`npm run test:full -- human`) at the end of its milestone.
- Don't deploy, push, log in, create accounts, or wait for answers. Decide and note it.
- **Disk:** check free space before large-file tests (`Get-PSDrive C` / `df`). Skip any test that would leave under 15 GB free. **Every test and script deletes its own temp folders and profiles when it finishes, even if it fails.** Run 3 filled the 237 GB drive with leftovers.
- **Signing key:** runs can't read the owner's private key. For local desktop builds, turn updater artifacts off (e.g. `npx tauri build --config '{"bundle":{"createUpdaterArtifacts":false}}'`). Signed builds happen only in the GitHub release workflow.
- **Connectivity (owner decision 2026-12-07; replaces every older connectivity and hosting rule, here and in the spec):**
  - **Privacy is #1.** Everything is end-to-end encrypted twice (connection + file layer). Never publish IP addresses in readable form. Untrusted contacts only ever get Tor and Nearby.
  - **Account-free and free forever:** Beam runs NO servers and uses NO service needing an account. No Cloudflare, no TURN with sign-up.
  - **Works with only two people:** no reliance on other Beam users.
  - **Fully automatic:** the path racer picks routes; users choose nothing except Trust and Private mode.
  - **No file size or file count limits** on any path.
  - **`docs/connectivity.md` is the source of truth** for connectivity.
  - **Hostile networks:** Beam must work automatically with UDP fully blocked, only TCP 443 open, Tor blocked or no network at all (relays over 443, Tor bridges, Nearby, Capsule). Each fallback has a test that simulates that network and proves the transfer completes. Hand-test results from one place never justify removing, simplifying or deprioritizing a path or fallback.
  - **Never leave the app unable to connect.** The Cloudflare Worker stays until its replacement passes the same tests, and trust is enforced only once Tor works.
- **Security model (fixed):**
  - PAKE runs before SDP, and room secrets stay in the `#` fragment.
  - Every payload is app-layer encrypted, including through relays: AES-256-GCM (XChaCha20-Poly1305 only where the design allows it).
  - Relays and discovery services see only ciphertext and random-looking ids. No analytics or third-party runtime scripts. The strict CSP stays.
- **Skills:** impeccable, ui-ux-pro-max and emil for UI and motion; pr-review-toolkit in F2. Never stop for their questions.
- **Owner decisions:**
  - "Ask before receiving files" is **ON** for people who aren't your own linked devices.
  - Your own linked devices auto-accept.
  - "Always accept from this person" can be set per contact.

## Engineering standards (every task, every commit)
The owner wants bloop to be **insanely lightweight, smooth and efficient on every platform, with clean modular code.** Treat these as acceptance criteria for every task, not a separate phase:
- **Modular:** one job per module, with clear boundaries:
  - `transport/` (signaling, relay, WebRTC, route switching)
  - `crypto/`
  - `transfer/` (chunking, queue, resume, storage)
  - `people/` (contacts, presence, merges)
  - `room/` (scene, furniture)
  - `platform/` (web, iOS, desktop adapters)
  - `ui/` by feature
  - Keep files under ~300 lines and functions small. No feature reaches into another's internals; it goes through a typed interface.
  - Pure logic stays framework-free and unit tested.
- **Refactor as you go:** when you touch messy code, leave it cleaner (same behaviour, tests green). Delete dead code, unused dependencies, old styles and leftover run 1–3 features that nothing uses.
- **Lightweight:**
  - Every dependency must earn its place (check its size). Prefer the platform's built-in APIs.
  - Lazy-load everything not needed for the first screen.
  - No large images: SVG/CSS art, subset fonts.
- **Smooth:**
  - 60 fps animations, transform/opacity only. No layout thrash.
  - Heavy work (crypto, hashing, chunking) in workers with transferable buffers.
  - Pause animations and timers when hidden or idle. Debounce saves.
  - No memory growth during long transfers or long sessions.
- **Native per platform:** a `platform/` adapter layer, so each platform uses its best native path:
  - **Desktop (Tauri):** native file dialogs, streaming saves to disk, tray, notifications, autostart; no service worker; minimal idle work.
  - **iPhone/Safari:** PWA, share sheet, audio unlock, Safari-safe storage.
  - **Android/Chromium:** PWA, the File System Access API where available.
  - Platform checks live only in `platform/`, never scattered through the UI.
- **Budgets** (enforced by `npm run budget`, which fails the build):

  | What | Budget |
  |---|---|
  | Initial JS | ≤ 100 kB gzipped |
  | Room chunk | ≤ 90 kB gz |
  | CSS | ≤ 25 kB gz |
  | First screen interactive (local) | < 1 s |
  | Room animation | ≥ 55 fps on desktop |
  | Desktop installer | ≤ 12 MB |
  | Tray app idle CPU (after 1 min) | < 1 % |
  | Tray app idle RAM | < 200 MB |
  | Memory during a 2 GB transfer | < 500 MB |

  Record actual numbers in PROGRESS.md whenever a task changes them. If a budget can't be met, explain the bottleneck rather than loosening it.

---

## Tier 0: it must work (nothing else starts until P1–P5 are DONE)

### P1: "As a person" test suite + find the real cause
- Add `npm run e2e:human`: **two separate real browser processes** (installed Edge + Brave; Chrome too if installed), each with a **persistent on-disk profile** in a temp folder (deleted afterwards).
  - **Default flags only:** no mDNS disabling, no fake-device flags, no `bloop-test-*` localStorage flags, no storageState shortcuts, no forced relay.
  - They use the real `npm run dev` (started by the test the same way a person starts it). They go through the UI only: onboarding, Create Room, Copy link, paste the link in the other browser, the host taps **Allow**, wait for the desk to appear, then send a 20 MB PDF and a chat message each way.
  - Also a variant over the `dev:phone` HTTPS LAN address (accepting the self-signed cert).
- **Reproduce both failures** from the owner's screenshots ("nobody here yet" on both sides with no Allow prompt, and "Can't reach this device"). Add connection diagnostics to Copy debug info:
  - signaling events, approval state
  - local and remote candidate types (host / mDNS `.local` / srflx / relay)
  - the selected pair, ICE and DTLS states
  - whether the relay fallback was tried and why it didn't take over
- **Write the root causes in plain words** in PROGRESS.md. Likely suspects:
  - mDNS `.local` candidates mishandled or filtered.
  - The approval flow losing the prompt or holding the joiner forever.
  - Stale dev servers or ports, or the proxy pointing at the wrong Worker port.
  - The CSP blocking a dev connection.
  - The relay fallback only triggering on a "hard" failure.
  - Test-only flags masking real behaviour.

**Check:** `e2e:human` reproduces the failures before the fix, with the evidence in PROGRESS.md. If something can't be reproduced, list exactly what was tried.

### P2: Always connects: relay first, then upgrade to direct
- **Connect instantly over the encrypted Durable Object relay**, and at the same time try WebRTC ("happy eyeballs").
  - When a direct path works, **move the session over seamlessly**, even mid-transfer (resume from the last verified chunk). If direct drops, fall back to the relay without the user noticing.
  - "Direct only" (setting) still refuses the relay.
  - The route chip updates live.
- Handle mDNS `.local` candidates properly. (STUN, TURN and the Durable Object relay are being replaced: see `docs/connectivity.md`.)
- **"Can't reach this device" may only appear if the signaling server itself is unreachable.** Then say exactly that, offer Retry, and suggest a hotspot.
- **Joining must be obvious:**
  - The joiner sees a clear "Waiting for <host name> to let you in…" screen, not an empty room.
  - The host gets an unmissable Allow / Deny prompt: a banner on top of everything, a sound, and a notification if hidden. It stays until answered and is also listed in the room ("1 waiting at the door").
  - The approval state survives reloads on both sides. If the host is gone, the joiner is told so.
- **The "1 connected" count is correct** on both sides.

**Check:** in `e2e:human`:
- Brave↔Edge connect within 3 s (over the relay) and switch to direct within 15 s.
- With UDP blocked for one browser (`--force-webrtc-ip-handling-policy=disable_non_proxied_udp` or equivalent), the transfer completes over the relay.
- Approval: Allow and Deny work through the UI, both sides' counts are correct, and the prompt survives a host reload.
- Run the full flow **20 times in a row with no failure.**

### P3: iPhone and Safari
WebKit has no WebRTC in Playwright on Windows, so:
- Make every iOS-specific path have a tested fallback: relay-first connecting (P2), storage without OPFS sync handles (IndexedDB chunk store or a memory stream for small files, streaming to the share sheet for large ones), and audio unlock.
- Add **Settings > Connection test > "Run a full self-test"**. It joins a private loopback room with an echo partner on the server, or with a second tab if one is open. It sends a 5 MB test file over the relay and then directly, checks the hash, and shows **Pass/Fail per step with a Copy report button**. The owner can run it on the iPhone in one tap and paste the report.
- Run the WebKit project for everything that doesn't need WebRTC (UI, storage fallbacks, onboarding).

**Check:** unit tests for each Safari fallback. The self-test passes in Edge and Brave in `e2e:human` and reports clearly when a step is forced to fail.

### P4: Fast, unlimited files
- Measure first: add `npm run bench` (real Edge↔Brave on one PC) that prints MB/s for 200 MB direct and over the relay, plus CPU time.
- Then optimise:
  - Use the largest safe chunk size (respect `sctp.maxMessageSize`, up to 256 KB).
  - Use several data channels per transfer when it helps, with no per-chunk round trips.
  - Tune `bufferedAmountLowThreshold`.
  - Keep encryption and hashing off the main thread (workers with transferable buffers).
  - Send several files concurrently, and stream to disk so memory stays flat.
- **Targets on one PC, direct:** 40 MB/s or more. Relay: as fast as the Worker allows, with the limit noted.
- **Unlimited size:** test 2 GB in `e2e:human` (only when 30 GB or more is free). Memory stays under 500 MB.

**Check:** the bench numbers are recorded in PROGRESS.md before and after, the targets are met or the bottleneck is explained, and the 2 GB transfer verifies.

### P5: Dev tools behave
- **Ctrl+C in `npm run dev` / `dev:phone` must stop everything,** including the Worker (workerd) and Vite. On Windows, kill the whole child process tree.
- Add **`npm run stop`**, which kills only leftover bloop dev processes (match on this project's path) and frees ports 8787/5173.
- `dev` warns if an old bloop server is already running and offers to stop it.
- Tests clean up their temp folders, and `npm run clean:temp` deletes any `bloop-*` leftovers in the OS temp folder.

**Check:** a script test starts `dev`, sends Ctrl+C (or the Windows equivalent), and confirms no bloop processes remain and the ports are free. `clean:temp` works.

### Q1: Lean, modular foundation (before any new feature)
With P1–P5 done, restructure the codebase into the module layout from "Engineering standards", so the Tier 1 features are built on clean ground:
- **Split the big files** (`mesh.ts`, `store.ts`, `Room.tsx` and anything over ~300 lines) into focused modules behind typed interfaces.
- **Create `platform/`**, and move every browser, desktop or iOS check into it.
- **Remove dead code** and unused dependencies (check with a tool like `knip` or `depcheck`, run via npx, with no new runtime dependency).
- **Add `npm run budget`,** which measures the bundle, CSS and first-screen timing and fails over budget. Add a long-session test (30 minutes with chat and 50 transfers, or a faster equivalent) that checks memory doesn't grow.

Behaviour stays identical: every existing test passes **without edits to its assertions**.

**Check:** `npm run test:full` passes. `npm run budget` passes, with the before and after numbers recorded. A dependency list with a reason for each one is in `docs/architecture.md`, along with a one-page module map.

---

## Tier 1: the new features

### N1: Vibrant "fiber-optic" look, official and secure
The owner finds run 3's look too plain. Target the feel of **fiber-optic light ornaments**: glowing strands that fade from violet to pink to amber to green to cyan, with bright tips, on a deep background. Keep the interface clear and trustworthy.
- **Dark theme is the hero:** a deep navy/ink background (`#07071A`-ish) with a soft multicolour glow. Light theme stays bright and colourful, not grey: soft tinted surfaces and the same strand colours.
- **Fiber strands are the signature:**
  - Connection lines between desks are glowing fiber strands with a slow colour shift and bright travelling tips. They burst into a **fiber "bloom"** (a spray of thin light strands) when a file arrives: that's the visual "bloop".
  - The wordmark "bloop" uses a multicolour strand gradient (no logo art).
  - Primary buttons get a subtle glowing edge.
- **Keep it official:**
  - Text and controls stay crisp and calm (Inter, clear hierarchy, AA contrast).
  - Colour lives in the room, strands, avatars, progress and celebrations, never behind body text.
  - Security cues stay calm and clear.
- **Reduce effects** turns the glows and animation down to static colour.

**Check:** contrast passes in both themes. Screenshots at desktop and phone size, light and dark, reviewed against "vibrant but trustworthy". Performance: the room animates at 60 fps on desktop (measure with a performance trace) and pauses its animation when the tab is hidden.

### N2: Room fixes from the owner's screenshots
- **Desk and furniture scale:** the room looked empty, with a tiny desk and a huge rug. Scale desks, avatars and furniture so a room with 1–8 people looks full and cozy, and the starter layout fills the space nicely.
- **Waiting and connecting people show up inside the room:** someone waiting to be let in stands **at the door**, and someone connecting walks to their desk with a pulsing strand. No more separate "Connecting…" card outside the room.
- **Empty room:** show the room code and "Share this code" in the room itself (on the wall or as a sign), not "To: nobody here yet". The send bar says "Waiting for someone to join".
- **Composer:** when someone is there and nobody is picked, auto-pick (lone device), or make the first tap obvious.

**Check:** e2e tests for the door, the walk-in and the empty state. Screenshots reviewed.

### N3: People you know, online/offline, and a send queue
Rooms are temporary. Add **people you know** so bloop works like a messenger for files:
- **Contacts:** anyone you've connected with can be saved ("Save to my people", automatic for your own linked devices). They're kept **only on your device**: name, colour, identity key, verified state.
- **Presence with no server:** contacts find each other through the rotating, encrypted records in `docs/connectivity.md` (Mainline DHT, Nostr, mDNS).
  - Status for each person and device: **Available** (tray app running), **Open now** (app open), or **Offline**, shown on their desk or card and in a **People** list.
- **Sending to someone offline:** the files go into a **queue on your own device** (the server stores nothing). They show as visibly queued, for example a **stack of parcels on their desk** or a "Queued: 3 files, 120 MB, sends when Alex is online" card, with Cancel.
  - When both are online, the queue sends automatically (respecting their accept rules) and the parcels fly across a strand.
  - The queue survives restarts (files referenced or copied to app storage, owner's choice in Settings; default: keep a reference on desktop, a copy on the web).
- You can open a direct "1-on-1" with any contact, with no room code needed: it uses the contact's records and the same encryption, and the same desks UI with just the two of you.

**Check:**
- Unit tests for rendezvous key derivation (same on both sides, unlinkable across pairs).
- e2e:
  - Presence changes Offline → Open now → Offline.
  - Queue while the other side is closed, then open it, and the files arrive and verify. The queue survives a reload of the sender.
  - A capture of what reaches relays and discovery services contains no names, keys, filenames or readable IP addresses.

### N4: Tray app (desktop): always ready
- **System tray / menu bar icon** (Tauri tray). Closing the window **hides it to the tray** instead of quitting. Make it a single instance.
- **Launch at login:** tauri-plugin-autostart, a toggle in Settings, **on by default** for the desktop app, with an explanation shown on first run.
- **While in the tray:** stay connected for presence (N3), and receive bloops and files following the accept rules. Incoming files that need approval show a **native notification** ("Alex wants to send you 3 files"); clicking it opens bloop at the Accept/Decline card. Auto-accepted files save to the download folder (Settings) with a notification.
- **Tray icon states:** normal, an **unread badge or dot** for new bloops, a "receiving" animation or progress in the tooltip, and Do not disturb.
- **Tray menu:** Open bloop, Status (Available / Do not disturb), Send files… (opens the picker and then who to send to), Recent bloops, Quit.
- Low resource use while idle: no room animation, and minimal CPU. Measure idle CPU and RAM and record them.
- Windows now. macOS menu bar and Linux tray code are written and built in CI.

**Check:** unit tests for the window-close behaviour and the accept rules. A desktop build with updater artifacts off succeeds. A scripted launch of the built app shows the tray icon, the hidden window keeps the presence socket, and a file sent from a browser arrives while the window is hidden (automate with tauri-driver or WebDriver if possible; otherwise note it as the owner's manual test). Idle numbers recorded.

### N5: Accept rules
- **Defaults:** ask first for everyone except your own linked devices.
- Per contact: **Always accept from <name>**.
- Settings: download folder (desktop), "Ask first" toggles.
- Queued files from a contact follow the same rules.

**Check:** e2e tests: an unknown person needs Accept, a linked device arrives automatically, and "Always accept" works and persists.

---

## Carried over from run 3 (after Tier 1)
**Owner decision:** the extras (B1–B5, the guest pass and the spec's "Later" items) come after the F items, just before FINAL. The order in `PROGRESS.md` is the one to follow.

### A15-finish: Updates, verified
Run the tests that never ran because of the full disk: the six large-file tests (A14 list), the full chromium + firefox suite, and `e2e:real`. Build the desktop app locally with updater artifacts off. The public key may be in `tauri.conf.json` (owner step), with `OWNER/REPO` still a placeholder. Mark A15 DONE when everything passes.

### B1–B6, C1–C3: run 3 Tier B and C, unchanged
Do these in the order in run 3's OVERNIGHT.md (in git history): B1 lines/upgrades/achievements (fold them into N1's strands, so tiers make the fiber strands fancier), B3 sending extras, B4 privacy tools, B5 everyday settings, C3 guest pass. Each keeps its checks. B2 Web Push waits for an owner decision (it needed a Worker), B6 export is the design's Capsule, and C1 LAN mode and C2 Bluetooth are replaced by `docs/connectivity.md`.

---

## Finish

### F1: Polish pass
- Contrast.
- Regenerate all screenshots, including: onboarding, the waiting-at-door state, the Allow prompt, the room with 1/2/4/8 people, queued parcels, the People list with online/offline states, the tray menu (desktop), settings, the self-test result, and a fiber bloom mid-animation.
- Review each one for "a first-timer understands it in 3 seconds" and "vibrant but trustworthy".

### F2: Final check and summary
- Run `npm run test:full` and `npm run budget` (every budget met, or the bottleneck explained).
- Run pr-review-toolkit and fix real issues. Rebuild the desktop app (updater artifacts off). Update `TESTING.md`.
- `MORNING.md` in plain words:
  - The **root causes from P1**.
  - The bench numbers, and every budget's actual value.
  - What's done per tier, and what's blocked.
  - **The owner's 10-minute manual test:** Brave↔Edge, the iPhone self-test with its report pasted back, iPhone↔PC file send, installing the desktop app, closing it to the tray, receiving a file while hidden, and the offline queue.
  - Risks.

## Working rules (every run)
1. Start: read PROGRESS.md and `git log --oneline -5`. If "In progress" is not empty, finish or revert that item FIRST.
2. Take the top item from "Next". Before coding, move its lines unchanged (number and tags) to "In progress" and commit.
3. Work in small steps. After each step: build, run relevant tests, commit with a clear message.
4. A step is only done when it builds and its tests pass. Never mark something done that you haven't verified.
5. When an item is done: move it to "Done" (one line), clear "In progress", commit.
6. If you hit a blocker, put the item back in "Next" with `[blocked]` before its title (after `[hard]`), write why under "Known issues", commit, and move to the next item. Skip `[blocked]` items.
7. Never end a step with uncommitted changes.
8. Keep PROGRESS.md short: when "Done" gets long, collapse old entries into a one-paragraph summary.
9. Only read the files you need for the current item. Don't re-explore the whole codebase each run.
10. `[hard]` marks security-critical or difficult items. `overnight.ps1` runs Opus when the top item has it and Sonnet when not. A run works only on items of the same kind as its first one, in order, and ends at the first of the other kind. Tag new items that touch crypto, keys, identity, pairing, trust, routing or Tor.

## Testing rules
- NEVER run test suites in the background. Run them in the foreground and wait for the result.
- Every test command must have a timeout (max 10 minutes). If it times out, treat it as a failure.
- While working, run ONLY the tests related to your change: `npm run test:quick`, or `npm run test:quick -- <spec name>`.
- `npm run test:full` runs only at the end of a milestone letter and in FINAL. Run one stage per command (`npm run test:full -- <stage>`, with the command timeout at 10 minutes), each stage once.
- Before running browser tests, make sure no previous test servers or browsers are still running. Kill them after tests finish.
- If the same test or suite fails or hangs twice, STOP: record it under Known issues with the error, commit your work, and move on.
- Commit working code BEFORE running the slow full suites, so progress is never lost.

## Efficiency rules
- Read CLAUDE.md first; only open files needed for the current item. Don't re-explore the codebase.
- Use npm run test:quick while working. Run npm run test:full only when finishing a whole milestone letter (e.g. all of Q), and in FINAL.
- Never print huge outputs (full logs, whole files, big diffs). Use quiet reporters, --stat, tail, or grep for errors.
- Do up to 3 related items per run. NEVER stop in the middle of an item: always finish it fully (code, tests, PROGRESS.md, commit). Only start another item if the run is under ~60 minutes. Accuracy and completeness always come before speed.
- If every remaining item is blocked or NEEDS HUMAN, write ALL WORK COMPLETE (BLOCKED) at the top of PROGRESS.md, explain why, commit and end.

## Quality rules
- No placeholders, TODO stubs, mocks or temporary workarounds in production code.
- Never weaken, skip or delete tests to make checks pass. Never suppress errors.
- Never claim a check passed unless it was actually run in this run.
- Fix root causes. Don't repeat a failed approach without new evidence.
- No scope creep: no unrelated refactoring or extra features. Stop an item when its "Done when:" is met.
- Don't use subagents unless an item truly needs parallel research.
- Before marking an item done, re-read its "Done when:" and confirm each part explicitly.
