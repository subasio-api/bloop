# Bloop: overnight run

You are running unattended. Nobody can answer questions until morning.

## How to run (read this every time)

1. Read this file, then `PROGRESS.md`.
2. Pick the **first task below that isn't marked DONE or BLOCKED** in `PROGRESS.md`. Do only that task.
3. Do the task, then run its **Check**. Fix failures until the check passes. Never weaken or delete a test just to make it pass.
4. Run `npm run test` and `npm run build`, so you don't break earlier work.
5. Commit on the `overnight` branch with a clear message (e.g. `T2: vibrant theme`). Never push. Never commit secrets, `.dev.vars`, certificates, `node_modules` or `overnight-log.txt` (add it to `.gitignore` if it isn't there).
6. Update `PROGRESS.md`: mark the task `DONE` with 1–3 lines of notes, or `BLOCKED: <reason>` if it needs a login, hardware or a decision from the owner. Then stop. The next run picks up the next task.
7. If every task is DONE or BLOCKED, write `MORNING.md` (task T12), then put `ALL DONE` on the last line of `PROGRESS.md`.

Rules:
- Plugins: for UI and design work (T2 especially) use the **impeccable**, **ui-ux-pro-max** and **emil** skills; for motion and animation, emil first. In T12, run the **pr-review-toolkit** reviewers on the overnight changes and fix real issues they find. Don't use any skill that asks the owner questions or waits for approval: decide yourself and note it.
- Don't deploy, push, log in to anything, or create accounts. Don't ask questions: make the sensible choice and note it in PROGRESS.md.
- Keep everything in the existing security model: the server sees only the nameplate, PAKE before SDP, the secret stays in the URL `#` fragment, no plaintext through signaling.
- If a task will clearly take more than one run, do a solid chunk, commit, note exactly where you stopped under the task in PROGRESS.md, and leave it unmarked so the next run continues it.

---

## Tasks

### T1: Rename to Bloop
Rename the app from Beam to **Bloop** everywhere users or tools see it: page titles, PWA manifest (`name: "Bloop"`, `short_name: "Bloop"`), README, package names (`@bloop/web`, `@bloop/signal`, etc.), wrangler worker name (`bloop-signal`), UI text, log prefixes, IndexedDB/OPFS database names. For storage names, migrate or keep the old keys readable so existing data isn't lost. Don't rename the folder `C:\Dev\Beam`.
**Check:** a case-insensitive search for `\bbeam\b` finds only intended uses (like the verb "beam" in copy). Tests and build pass.

### T2: Vibrant visual overhaul (light + dark mode)
Make the app feel bold, colourful and fun, with the energy of a bright party game like Fall Guys, but **not** a candy-coated copy. Colour should dominate the screen, balanced by real darks and lights so the hierarchy stays clear. Don't use any Fall Guys characters, bean shapes, logo, fonts, sounds or assets.

- **Two themes:** light and dark, both vibrant. Follow the system setting (`prefers-color-scheme`) by default, plus a sun/moon toggle in the header. Remember the choice in localStorage and apply it before first paint, so there's no flash.
  - **Light:** a soft off-white base (`#F7F5FF`), with a big saturated gradient band or blobs behind the main areas (violet to cyan, coral to sunny). White cards with deep ink text (`#16133A`).
  - **Dark:** a deep indigo-black base (`#0F0C29` to `#1B1650`), with glowing saturated accents and colour-tinted cards (`#221C5C`). Off-white text (`#F4F2FF`).
  - In both themes, colour should cover most of the screen: gradient bands, coloured device cards, coloured buttons. Neutrals are for text, panels and breathing room.
- **Accent palette** (device colours and buttons, tuned slightly per theme for contrast): electric violet `#7C4DFF`, hot pink `#FF3D8B`, coral `#FF6B4A`, sunny `#FFC83D`, lime `#6EE04A`, cyan `#22C7F0`, mint `#2EE6B8`. Every text/background pair must meet WCAG AA in both themes (4.5:1 for body text, 3:1 for large text and UI). Write a small contrast-check script.
- **Shapes:** rounded corners (16–24px), chunky buttons with a solid darker bottom edge that presses down when tapped, bold 2–3px outlines on key elements only (not everywhere). Clear elevation: shadows in light mode, glows in dark mode.
- **Type:** self-hosted Fontsource fonts so they work offline. A chunky rounded display font (**Lilita One** or **Titan One**) for headings, room codes and names. **Nunito** or **Fredoka** for body text.
- **Avatars:** an original round "bloop" blob mascot per device, in its colour, with simple eyes and a device badge (laptop, phone, desktop), drawn as SVG. A small wobble on hover or when it receives something.
- **Motion (motion/react):** snappy springs on cards and buttons. Cards pop in when someone joins. A colour streak when sending. Confetti in palette colours when a transfer finishes. A bouncing-dot "typing…". Keep it fast, not floaty. Respect `prefers-reduced-motion`.
- **Room code:** shown as three chunky tiles (word, number, word) in different accent colours, with Copy and the QR code.
- **Hierarchy:** keep Home as two giant buttons, and the Room as people on top, the drop box in the middle, chat on the side (a drawer on phones). The primary action on each screen is the biggest, most saturated thing. Secondary actions are quieter.
- Update the PWA icons, favicon and theme colour (light and dark) to a bloop blob mark.

**Check:** Playwright screenshots in **both light and dark mode** of Home, Join, Room (2 and 3 peers), the join popup, a transfer in progress and chat, at desktop 1440×900 and phone 390×844. Save them in `screenshots/light/` and `screenshots/dark/`. Look at each one and fix overlaps, cut-off text, dull or washed-out areas and crowding. The contrast script passes for both themes. The theme toggle works and persists after a reload. All existing e2e tests still pass (update selectors only if labels changed).

### T3: Fix rename/merge being lost on a quick reload
Make people edits durable: update state first, then write to IndexedDB at once; queue writes in order; flush on `visibilitychange` (hidden) and `pagehide`. Optionally mirror to `localStorage` as a synchronous backup and reconcile on load.
**Check:** an e2e test that renames and reloads **immediately** (no pause) passes 20 times in a row (`--repeat-each=20`).

### T4: Lock down the relay credentials endpoint
`/ice` currently hands out relay credentials to anyone. Change it so only a device in a live room gets them: the room's Durable Object issues a short-lived signed token (HMAC, about 5 minutes) to connected members, and `/ice` requires a valid, unexpired token for a room that exists. Add a per-room rate limit. Without a TURN key configured, it still returns STUN only.
**Check:** unit/integration tests: no token gives 401, an expired token 401, a token for a closed room 401, a valid token 200. The e2e suite passes.

### T5: Real linting
Add ESLint (flat config, typescript-eslint, react-hooks, jsx-a11y) and Prettier. `npm run lint` runs ESLint plus typecheck, and `npm run format` runs Prettier. Fix all errors. Fix warnings where it's quick, otherwise note them.
**Check:** `npm run lint` exits 0.

### T6: Firefox and Safari engine testing
Add Playwright projects for `firefox` and `webkit` (WebKit is the closest we can get to iPhone Safari on Windows). Run the full e2e suite on all three. Fix real app bugs. Where an engine truly lacks a feature in Playwright (for example a file picker), skip that test on that engine with a comment explaining why, and make sure the app has a working fallback.
**Check:** the suite passes on chromium, firefox and webkit. Document any skipped tests in PROGRESS.md.

### T7: Offline QR pairing (no server)
Add "Pair offline" for two devices on the same Wi-Fi with no internet or signaling server. Device A shows a QR code with its PAKE message and encrypted SDP offer. Device B scans it and shows a QR code with its answer, which A scans. Keep the same room-code PAKE and encryption, so pairing still needs the code words. Compress the SDP (strip unneeded lines, deflate, base45/base64url) so it fits in a scannable QR code; use an animated multi-part QR code only if needed. The app shell must load offline (PWA cache).
**Check:** unit tests for SDP compress/decompress round-trip. An e2e test that does the exchange by passing the QR payload strings between two contexts with signaling turned off, then sends a file.

### T8: Windows desktop app (Tauri 2)
Add a `desktop/` workspace that wraps the web app with Tauri 2. Use `tauri-plugin-dialog` for native save dialogs and `tauri-plugin-notification` for transfer-finished notifications. Turn the service worker off inside Tauri. App name Bloop, using the T2 icon. Build an unsigned Windows installer. Mac and Linux builds can't be done on this PC; note them as follow-ups.
**Check:** `npm run desktop:build` produces an `.msi` or `.exe` under `desktop/src-tauri/target/release/bundle/`. Launch the built app once to confirm it opens (screenshot if possible). Write the install steps, including the SmartScreen warning, in README.

### T9: Bluetooth spike (research only)
In `desktop/src-tauri`, add a Rust module that uses `btleplug` to scan for nearby devices advertising a Bloop service UUID, plus a short `docs/bluetooth.md`. That doc covers: the peripheral (advertising) options on Windows, macOS and Linux and which crates or APIs work, the planned GATT layout (control + data characteristics, chunking, PAKE over BLE) and expected speed. Don't try to finish the transfer path: it needs two physical devices.
**Check:** it compiles. `docs/bluetooth.md` exists. Mark the rest `BLOCKED: needs two devices to test`.

### T10: Android APK (optional, last)
Only if the Android SDK, NDK and a JDK are already installed (check; **don't install them**): add Tauri Android support and build a debug APK. Otherwise mark it `BLOCKED: Android SDK not installed` and add the setup steps to README.

### T11: Deploy preparation (don't deploy)
Prepare everything so deploying is a few commands in the morning:
- wrangler config for the signal Worker (`bloop-signal`) and a Pages project name placeholder (`bloop-<something>`; plain `bloop` is likely taken).
- Document every secret and variable (`TURN_KEY_ID`, `TURN_KEY_API_TOKEN`, the HMAC secret, etc.).
- Production build settings, plus `npm run deploy:signal` and `npm run deploy:web` scripts that the owner runs.
- `DEPLOY.md`: a numbered checklist that includes creating a Cloudflare Realtime TURN key in the dashboard.

**Check:** `npm run build` makes a production bundle that points at a configurable signal URL. `DEPLOY.md` exists.

### T12: Final check and morning summary
Run everything: `npm run lint`, `npm run test`, `npm run build`, and the full Playwright suite on all browsers, twice. Write `MORNING.md` for the owner in plain language:
- What got done
- What's blocked and why
- Test results
- How to try it now: `npm run dev` and `npm run dev:phone`
- The exact morning steps: phone test, deploy, eduroam test
- Any risks

Then put `ALL DONE` as the last line of `PROGRESS.md`.
