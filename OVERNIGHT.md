# Bloop: run 3, the "final dev build" pass

You are running unattended, possibly across several sessions. Nobody can answer questions until the owner returns.
Runs 1 and 2 are merged into `main` (notes in git history). The owner's full product spec is in `docs/BLOOP_FINAL_PLAN.md`. Read it once at the start of each session. **This file decides the order and wins wherever the two disagree.** The deliberate differences are listed under "Decisions already made".

**Goal of this pass:** a standalone app (installable web app + desktop app) that works perfectly on its own, can receive updates later, and covers everything in the spec, done in priority order. Tier A is the 1.0 core. Tier B is "should have". Tier C is "if there's time". **Never start a Tier B task while a Tier A task is unfinished.**

## How to run (read this every time)

1. Read this file, then `PROGRESS.md`. In a new session, also skim `docs/BLOOP_FINAL_PLAN.md`.
2. Pick the **first task not marked DONE or BLOCKED**. Do only that task (or one clearly marked chunk of it).
3. Do it, then run its **Check**. A task is DONE only when its checks pass, **including the real-browser set** (`npm run e2e:real`, created in A1) wherever the task touches transfers, connections or UI. Never weaken or delete a test to make it pass.
4. Run `npm run lint`, `npm run test`, `npm run build` and the Playwright suite (chromium + firefox). If ports are held by stale servers, use `node scripts/e2e-alt-ports.mjs`.
5. Commit on `overnight-3` with a clear message (e.g. `A7: top-down room`). Never push. Never commit secrets, private keys, `.dev.vars`, `*.local` env files, certificates, `node_modules` or `overnight-log.txt`.
6. Update `PROGRESS.md`: `DONE` + 1–3 lines, or `BLOCKED: reason`, or "in progress: stopped at …" for a multi-run task. Then stop.
7. When every task is DONE or BLOCKED, do F2, then put `ALL DONE` on the last line of `PROGRESS.md`.

Rules:
- Don't deploy, push, log in, create accounts, or wait for answers. Decide and note it.
- **Security model (fixed):**
  - The server sees only the nameplate.
  - PAKE runs before SDP, and the secret stays in the `#` fragment.
  - No plaintext through signaling or any relay. Every new message type (files, snippets, chat, requests, decor, games, receipts, push data) is encrypted end to end.
  - No analytics, telemetry or runtime third-party scripts or CDNs.
  - A strict Content-Security-Policy.
- **Skills:** use **impeccable**, **ui-ux-pro-max** and **emil** for UI and motion, and **pr-review-toolkit** in F2. Never stop for their questions.
- **Product feel:** official, clear and secure, with vibrant accents and a fun room. Zero learning curve: a first-timer understands every screen in 3 seconds. Fun should never get in the way of sending.

## Decisions already made (where this differs from the spec)
- **Room codes stay as word codes** (`tiger-42-moon`, link `/r/42#tiger-moon`) with PAKE, not `BLP-7K3Q`. That way the server never learns the password, which is stronger than rate-limiting a code it can see. Keep the current lockout and add per-IP rate limiting (A5).
- **Safety codes stay emoji-free:** 4 labelled fruits (already built) **plus a 6-digit number** for reading aloud. The owner wants no emoji anywhere.
- **Hashing stays BLAKE3** (already built and tested). Its role is the same as the spec's SHA-256.
- **Identity keys:** keep the existing Ed25519 device keys (audited @noble). Derive the app-layer keys from the PAKE key plus both identity keys with HKDF (WebCrypto), and use AES-256-GCM.
- **No logo.** The brand is the word **"bloop"** set in type. PWA and desktop icons use a simple lowercase "b" lettermark on the brand gradient, because the platforms require an icon.
- **Look:** the spec's section 4 replaces the run 1–2 "candy" style. Neutral surfaces, one violet-to-electric-blue brand gradient for primary actions, Inter (self-hosted via Fontsource), Lucide icons, an 8-pt grid, 12-px radius. **Most of the fun and colour lives inside the room scene** (A7).
- **Sounds:** use the owner's files in `web/public/sounds/` (`bloop.mp3`, `bloop-soft.mp3`). `bloop.wav` is the master copy: keep it in `assets/sounds-src/`, not in the shipped app. Delete the run 2 synthesized sounds.
- **The existing games and decor stay**, folded into the new room (A7).

---

## Tier A: the 1.0 core (in order)

### A1: Real-browser test set + real error details
Tests pass but transfers fail on the owner's real devices, so this comes first.
- Add Playwright projects using the **installed browsers**: `channel: 'chrome'`, `channel: 'msedge'`, and **Brave** via `executablePath` (search the standard Windows install folders; skip it if missing and note that). Add an `npm run e2e:real` script.
- All file tests use **path-based files** (`setInputFiles(path)`) copied to a fresh OS-temp folder:
  - Generated valid PDFs of 2 MB and 20 MB, PNG/JPG, a 300 MB file, and a 2 GB file (2 GB on real channels only, skipped if there's under 10 GB free disk).
  - Names with spaces, `%28`, `+`, brackets, unicode, and an emoji character in the *filename* (that's a test input, not UI).
- Every failure shows a plain message, plus a **Details** expander (raw `error.name`/`message`, the failed step: pick, hash, read, worker, encrypt, write, save) and **Copy debug info** (browser, OS, step, error, size and type; never contents or secrets). The same goes to the console.
- If `docs/bug-console.txt` exists, it's real console output from the owner. Read it first.

**Check:** `npm run e2e:real` runs, and the current file failure reproduces in at least one real browser, with the raw error captured in PROGRESS.md. If it doesn't reproduce, note exactly what was tried.

### A2: File transfers work everywhere
What the owner sees: chat and text work, but **every file fails** in both directions. This happens PC browser to PC browser (Brave, Chrome, Edge, Firefox) and iPhone Safari to PC. The sender says "the file couldn't be read, maybe it was moved or deleted", and the receiver mirrors it.
- Find the root cause with A1. Suspects:
  - A `File` read after its reference went stale (input reset, re-render, the 3 s paste-Undo delay, a structured clone to the worker).
  - The same File read in the worker and the main thread at once.
  - Brave blocking the File System Access API or limiting OPFS.
  - iOS Safari failing to slice or read inside a worker.
  - Error mapping hiding a receiver-side OPFS or quota error.
- Fix it so reading uses `file.stream()` (or one main-thread read) on every engine.
- **Saving:** stream to disk with the File System Access API where it exists. In Brave, Firefox and Safari, use a **service-worker streamed download**, and a blob download for small files. Partial files stay app-layer encrypted until they're complete and verified.
- **Clean filenames:** display them decoded (`Lab_04 (Student version).pdf`), sanitise them for saving, keep the original for display.
- Verify every file (BLAKE3) before Open/Save appears.

**Check:** real browsers (chrome, msedge, Brave if found) can send and receive the 2 MB/20 MB PDFs, images and 300 MB file in both directions through every send path (Choose files, drop, drop on a person, paste). The 2 GB file works on chromium-channel. A unit test simulates Safari-style File/storage behaviour and proves the fallback. The plain-words root cause is in PROGRESS.md.

### A3: Connections that always find a way
- **Stuck "Connecting…":** this happened when a phone joined by typed code under `npm run dev:phone`; QR worked.
  - Stale servers were on ports 8787/5173. `dev` and `dev:phone` must detect busy ports and pick free ones or fail loudly.
  - Replace ghost peers when the same device reconnects, and expire stale presence.
  - Do an ICE restart after 8 s. After 20 s, show a plain reason with Retry, and suggest a phone hotspot.
- **Connection ladder** (spec 3.2): host candidates, then STUN (`stun.cloudflare.com`), then **TURN over UDP, TCP, then TLS 443**, then a **WebSocket relay through the room's Durable Object** (chunks of 256 KB or less, app-layer encrypted, so the server sees only ciphertext).
  - The Worker mints short-lived Cloudflare Realtime TURN credentials, with the API key kept in a secret.
  - A `RELAY_MODE` setting (`turn` | `do-relay`) lets the owner switch without code changes, including when TURN can't be enabled for free.
- **Connection chip** on each device: `Direct · Local`, `Direct · Internet`, `Encrypted relay`. Tapping it gives a plain explanation.
- A **"Direct only"** setting refuses relays.

**Check:**
- e2e tests: typed-code join, reload mid-connect (no ghost left), and the timeout message plus a Retry that recovers.
- A transfer succeeds over the **DO relay** with WebRTC forced off, and the relay frames captured by the test are ciphertext only.
- TURN credential minting is unit tested against a mocked API. Real TURN needs a deploy, so note it for the owner's manual tests.
- The chip shows the right route.

### A4: App-layer encryption + key-change protection
- Encrypt **every** payload (file chunks, snippets, chat, file lists, requests, receipts, decor, games) with AES-256-GCM. The keys come from HKDF over the PAKE key plus both identity keys, with a fresh session key per transfer.
- **Group chat** is encrypted pairwise to each device.
- **Safety code:** 4 labelled fruits + a 6-digit number, shown in each device's popup. "Mark as verified" saves it locally. If a verified device's identity key changes, **block sending to it** and show a calm but clear warning until it's re-verified.

**Check:**
- A test that tampers with signaling to swap keys triggers the warning, and no data is sent.
- Relay captures are ciphertext only.
- Unit tests cover key derivation, the nonce never repeating, and refusing tampered ciphertext.

### A5: Joining safely
- **Join approval:** a newcomer finishes PAKE with the host first. The host sees "**Sam's iPhone wants to join. Allow / Deny**", with the device name sent encrypted. Other members connect to the newcomer only after the host approves (the host broadcasts the approved device list over the encrypted channel).
- Keep the host **room lock**.
- Per-IP rate limiting in the DO: 5 join attempts per minute.
- Link join and QR join both prefill.
- Rooms disappear 10 minutes after the last person leaves.

**Check:** e2e tests: deny means the newcomer never sees the others. Allow works. A locked room refuses. A flood of wrong codes gets throttled. Approval works when the host is on a phone-sized screen.

### A6: Design system + "bloop" wordmark
Apply spec section 4:
- Tokens for colour, type, spacing, radius and shadow, in light and dark.
- Inter at 28/16/13. The 8-pt grid, the 12-px radius, Lucide icons only.
- The brand gradient only on primary actions, your own device and connection lines.
- Motion of 150–250 ms ease-out. A **Reduce effects** setting (it also follows `prefers-reduced-motion`).
- WCAG AA contrast, 44-px touch targets, full keyboard use, screen-reader labels.
- **Remove the fiber-optic logo and all other logo art.** The header just says **bloop** in type. Make the "b" lettermark icons.
- Security cues: a lock and "End-to-end encrypted" in the header, and a check badge on verified devices.

**Check:** `npm run contrast` passes in both themes. A keyboard-only e2e tab-through of the main flow passes. Screenshots reviewed.

### A7: The room: a fun top-down space (the heart of the app)
Replace the light-ring scene with a **top-down room**, like looking down into a cozy office/lounge. It should be fun but never overwhelming.

**The room:**
- A floor (wood by default; the decor options are wood, tile, carpet, concrete and grass), walls around the edge with a window and a door.
- Soft lighting, and shadows under furniture.
- It looks good empty.

**People sit at desks:**
- Each person gets a **desk with a chair**. Their avatar is a simple top-down character (a round head and shoulders in their colour, **no face and no emoji**) with their name on a little tag.
- **Their devices sit on the desk** as small top-down items: laptop, phone, tablet, monitor. Each has a tiny connection light (green for direct, blue for relay).
- **You** sit at the desk at the front/bottom centre.

**Arranging people:**
- Drag a desk anywhere. It snaps to a soft grid, and desks never overlap.
- "Bring closer" and "Move to back" are also in the menu.
- Positions are saved locally per person and restored when they rejoin.
- **Tidy up** auto-arranges everyone.
- A new arrival walks in through the door to a free desk (a short 400 ms animation; instant with Reduce effects).

**Selecting and merging:**
- Tap a desk to select that person (their desk glows). Tap a device on the desk to pick just that device.
- **Merging = moving a device onto another person's desk** (drag the device item), or "Merge with…" from the menu.
- Splitting = dragging a device off onto the empty floor.

**Lines and decorating:**
- Connection lines run from your desk to each person as a cable/light across the floor. They're the canvas for B1's upgrades, so keep them a single component.
- **Decorate mode** (a button; normal mode can't move furniture by accident):
  - A small, curated set of **about 14 items**: rugs (round and rectangle), plant, tall plant, floor lamp, bookshelf, couch, beanbag, coffee table, whiteboard, poster, arcade cabinet, fish tank, record player, and a game table.
  - Snap to the grid, rotate in 90° steps, delete.
  - Furniture never blocks desks or taps.
  - **Starter layout:** a nice default room (rug under the desks, a plant, a lamp), so it looks good without effort.
- **Host's room syncs** to everyone, encrypted. Each user's own room is saved locally and used when they host. Reuse the run 2 decor sync and sanitising.

**Games and phones:**
- **Games:** the **game table** item, or a Games button, opens the existing games. Players' desks show a small score badge.
- **Phones:** the room scales to fit (desks get compact). Pinch and pan if it's crowded. Tap targets are 44 px or more. The room must stay readable at 390 px wide with 6 people.

**Check:**
- e2e tests: drag a desk, reload and rejoin, and the position is kept.
- Moving a device to another desk merges, and dragging it to the floor splits.
- Decorate mode places, rotates and deletes items, and a guest sees the host's room.
- Taps on desks work over rugs.
- Screenshots of an empty room, 2, 4 and 8 people, decorate mode, and phone size, in both themes, reviewed for clutter.

### A8: People, devices and recipients
- **Person popup** (tap a person's name tag or the "…" menu):
  - Their devices, each with its OS icon, connection chip, safety code and Verify button.
  - Rename (a local nickname) for the person or a device.
  - Merge with…, and Split.
- **"Link my device":** scan a QR code from your other device, and your own devices auto-merge as "You".
- **Recipient picker** in the send bar:
  - `To: [Alex ▾ MacBook ✓ iPhone ✓] [All]`, with per-device checkboxes, a per-person toggle, and an **All** chip.
  - **The selection stays** between sends and reloads (saved per room, locally).
  - **Exactly one other device means it's selected automatically.**
- Nicknames, merges and selections never leave the device.

**Check:** e2e tests: the selection persists after a send and after a reload. A lone device is auto-selected. Link my device merges. A capture shows that no nickname or merge data reaches the server.

### A9: Files and Chat, clearly separate
- **Chat** (right panel on desktop, a **tab beside "Files"** on phones) is only for conversation: header "Chat", subtitle "Talk with everyone here", bubble style.
- **Files** (main area) is only for transfers and snippets:
  - A big **Choose files** button, plus drag-drop anywhere and on a desk.
  - Typed text there is labelled **"Send text to copy"** and arrives as a snippet card with a big Copy button.
- **Show more / Show less** for anything over 6 lines or 500 characters, in both chat and the feed.
- **Accept selected files:** the receiver sees names and sizes (after the encrypted session starts) and picks what to download. There's a setting for **auto-accept from my verified devices**. A declined file is never transferred.
- **Request a file:** person or device, then "Request a file" + a short note. Their screen shows a card with **Choose files to send**. The request grants no browsing access.
- **Each file card:** type icon, clean name, size, sender, progress + speed, **Pause / Resume / Cancel / Retry**, and **Open / Save** after verification.
  - Resume from verified chunks after sleep, a disconnect or a network change.
  - Errors are grouped, with at most 3 visible. A card clears when its retry succeeds.

**Check:** e2e tests: chat text only in Chat, a snippet only in Files, a 2,000-character message collapses and expands, a declined file never transfers (byte count 0), a request leads to the files arriving, pause/resume works, and cutting the connection mid-transfer resumes and verifies.

### A10: Fits on one screen
At **1366×768** and **1440×900**, the header, room, send bar and the top of the Files feed are all visible **without scrolling**, with chat on the right. On phones (390×844), there are **Room / Files / Chat** tabs (or the room on top with a sticky send bar), so sending is reachable without scrolling. The first-visit hint collapses after "Got it" or after the first send.
**Check:** Playwright asserts the send bar's box is inside the viewport at all three sizes in both themes.

### A11: The bloop sound
Follow spec section 7 exactly:
- Decode once at startup with Web Audio, and unlock on the first tap (for iOS).
- **bloop.mp3** for a received file or text, a received file request, and a finished transfer. **bloop-soft.mp3** for a chat message and someone joining.
- No sound for your own actions, and at most one bloop per 1.5 s.
- Settings: on/off, volume, and "only for Limited items".

**Check:** unit tests for the throttle and the mapping. An e2e test with a stubbed AudioContext confirms the right sound for each event, and no sound for your own actions.

### A12: Notifications ("You have a bloop!")
Follow spec section 6 (except Web Push, which is B2):
- **All / Limited / None** (default Limited: only things sent to you directly, and chat that mentions you by `@name`).
- **Discreet mode** (default on) shows just "You have a bloop!".
- Local notifications when the tab is hidden, after asking permission from a button (never on load).
- An in-app toast, a title/badge unread count where supported, and native notifications in the desktop app.

**Check:** e2e tests: Limited ignores chat without a mention and notifies for a mention. Discreet hides names. Permission is only requested from the button.

### A13: Settings: one simple screen
A gear icon opens **one screen** with short sections and plain words, defaults chosen so nobody *needs* to visit:
- **You:** your name, this device's name.
- **Notifications:** All / Limited / None, Discreet, Sound on/off + volume.
- **Look:** System / Light / Dark, Reduce effects.
- **Privacy & security:** verified devices (with remove), Direct only, auto-accept from verified devices, Clear history.
- **Connection test:** the Diagnostics page (spec section 9). It shows which candidate types work, UDP reachability, TURN/TLS and the chosen route, runs locally and sends nothing.
- **About:** version, promises, "what Cloudflare can see" (spec 3.3, honestly), licence, **Check for updates**.

**Check:** e2e tests: every setting persists after a reload and takes effect (theme, sound, notification level, Direct only). Diagnostics runs offline-safe without errors.

### A14: Onboarding
At most **3 screens** on first launch, skippable:
1. What bloop is (choose files, choose who, send).
2. The encryption promise.
3. Your name, plus on iPhone the "Add to Home Screen" hint and an **Allow notifications** button (installed iOS only).

It never shows again, and you can replay it from About.
**Check:** an e2e test shows it once, Skip works, and the name entered appears on your desk.

### A15: Standalone app + updates
- **PWA:** `registerType: 'prompt'`, then a toast "A new version of bloop is ready. **Update**". Never reload during a transfer or game; wait until idle.
- An **Install bloop** button: `beforeinstallprompt` on Chromium/Brave/Edge/Android, and a short guide sheet on iOS. Hide it when already installed.
- **Desktop updater:**
  - `tauri-plugin-updater` using the GitHub Releases `latest.json`, with a placeholder `OWNER/REPO` documented in RELEASING.md.
  - Check on launch, and from About > **Check for updates**. Install and relaunch only when idle.
  - Generate the key pair with `npx tauri signer generate`, with the **private key at `%USERPROFILE%\.bloop-keys\updater.key`** (outside the repo, never printed or committed) and only the public key in the config.
- **CI (free on a public GitHub repo):**
  - `.github/workflows/ci.yml` runs lint, tests, build and chromium e2e on push and PR.
  - `.github/workflows/release.yml` runs on a `v*` tag. It uses `tauri-apps/tauri-action` to build Windows (MSI/NSIS), macOS (Apple Silicon + Intel) and Linux (AppImage/deb), signs update bundles with the `TAURI_SIGNING_PRIVATE_KEY` (+ password) secrets, and creates a draft release with `latest.json`.
- `npm run release -- 0.2.0`: bumps the version everywhere, updates `CHANGELOG.md`, makes a local tag, **never pushes**.
- Update `DEPLOY.md` and write `RELEASING.md` as plain numbered steps:
  - GitHub account + public repo, push.
  - Add the secrets.
  - Connect Cloudflare Pages to auto-deploy on push to `main`.
  - Worker secrets: ICE token, TURN key (if free), `RELAY_MODE`, VAPID keys.
  - Tag, then publish the draft.
  - The unsigned-app warnings: Windows "More info > Run anyway", macOS "Right-click > Open" / Privacy & Security > Open Anyway.
  - iPhone stays a web app.

**Check:** unit tests for the version bump and the idle-only update guard. e2e tests for the update toast (a simulated waiting service worker) and the install button's visibility rules. `npm run desktop:build` succeeds with the updater. Both workflows parse as YAML and were reviewed carefully. Note "CI not executed: needs GitHub".

---

## Tier B: should have (only after all of Tier A)

### B1: Connection lines, upgrades, achievements
Follow spec section 8, with everything stored **only in IndexedDB**:
- **Line style by time connected:** dotted, then solid, then glow, then a double pulse.
- **Transfer tiers at 10/100/1k/10k/100k:** Thread, Neon, Laser, Plasma, Ultra Laser. Each has a one-time skippable celebration of about 1.5 s.
- A profile badge, and an **Achievements** page with about 15 achievements (from the spec list).
- Reduce effects tones everything down.

**Check:** counts seeded in a test render the right tiers. A capture shows no counter data leaves the device.

### B2: Web Push
- VAPID keys live in the Worker.
- Push subscriptions are shared **only with your linked/verified devices**, over the encrypted channel. The Worker's `/push` endpoint sends a generic encrypted "You have a bloop!" to a supplied subscription. It's rate-limited and stores nothing.
- iOS needs the installed app plus the Allow button (A14).

**Check:** unit/integration tests with a mocked push service. The Worker stores nothing (asserted). Mark the real iPhone test for the owner.

### B3: Sending extras
- **Folder send:** keep the structure, reject `..` and absolute paths, keep both copies on a name collision.
- **Send this first.**
- **Delivery receipts:** "Saved" per device.
- **Send again** (reuses the selection).
- **Rename for this transfer.**

**Check:** e2e tests: a 500-file folder arrives intact, unsafe paths are rejected, and receipts appear.

### B4: Privacy tools
Next to a selected file:
- **Send a private copy:** strip EXIF/GPS from JPEG/PNG/HEIC where possible, with a preview of what's removed.
- **Crop or cover:** solid blocks, flattened to a new image.
- **Clean a link:** strip `utm_*`, `fbclid`, `gclid` etc. locally, and leave signed or unknown parameters alone.

**Check:** unit tests on fixture images (GPS gone, pixels unchanged outside the cover) and on link cleaning.

### B5: Everyday settings
- **Bandwidth cap**, and pause on metered connections where detectable.
- Desktop **save location** + "Show in Explorer/Finder".
- History stays local and clearable.

**Check:** the cap limits measured throughput in a test, and the desktop save location persists.

### B6: Encrypted export (`.bloop`)
For a verified device, using the age format (`typage`): a generic outer filename with the real names inside. Import in the app.
**Check:** a round-trip test, and the wrong device can't open it.

## Tier C: if there's time

### C1: Desktop LAN mode
Desktop-to-desktop only, with no internet: mDNS discovery plus local WebSocket signaling, using the same keys and encryption.
**Check:** an integration test with two desktop instances on loopback; real-network testing goes to the owner.

### C2: Bluetooth (desktop, experimental toggle)
Text, links and small files, building on the run 1 spike. If it can't be tested without two devices, build what compiles, mark the rest BLOCKED, and update `docs/bluetooth.md`.

### C3: Guest pass
A one-use, expiring invite link for a single transfer.

---

## Finish

### F1: Polish pass
- Re-run `npm run contrast`.
- Regenerate `npm run shots`: home, onboarding, join, empty room, a room with 2/4/8 people, decorate mode, a person popup, the recipient picker, Files feed states (in progress, paused, done, failed with details, request card, snippet), chat, settings, diagnostics, a game, the update toast. Desktop 1366×768 + phone, light + dark.
- Review **every** screenshot, and fix clutter, unclear hierarchy and anything a first-timer wouldn't understand in 3 seconds.

**Check:** contrast passes, and screenshot fixes are noted.

### F2: Final check and summary
- Run lint, unit tests, build (size report; initial JS under 150 kB gz), the Playwright suite (chromium + firefox) twice, and `npm run e2e:real` once.
- Run the **pr-review-toolkit** reviewers on everything since `main`, and fix real issues.
- Rebuild the desktop app.
- Write `TESTING.md`: the manual network checklist from spec section 9, as a table the owner fills in.
- Write `MORNING.md` in plain words:
  - The A2 root cause in 1–2 sentences.
  - What got done per tier, and what's blocked.
  - Test results and bundle size.
  - The owner's manual test list (Brave/Chrome/Edge file sends, iPhone Safari + Home Screen app, phone typed-code join, the desktop app launch + Check for updates).
  - The first-release steps from RELEASING.md.
  - Risks.
- Then put `ALL DONE` as the last line of `PROGRESS.md`.
