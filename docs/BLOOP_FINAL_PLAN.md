# Bloop: final plan to completion

Paste this whole file into the development chat. It is the single source of truth for finishing Bloop. Where it conflicts with older plans, this file wins. Project folder: `C:\Dev\Beam`.

**Instructions for the development chat**

1. Run 3 (S1–S8, already written in `OVERNIGHT.md`) goes first, unchanged. Don't rewrite it.
2. After Run 3, turn each later run below into an `OVERNIGHT.md` + `PROGRESS.md` pair in the same format as Run 3, one run at a time.
3. Before writing each run, read the latest `PROGRESS.md` and `MORNING.md`. Drop tasks that are already done, and carry over anything that failed.
4. Every task has acceptance checks. A task is done only when its checks pass in the real-browser test set (Run 3, S6), not just in unit tests.

---

## 1. What Bloop is

Bloop is a free, end-to-end encrypted app for sending files and text between your own devices and other people's: Mac, Windows, Linux, iPhone, and Android. You make a room, others join with a short code, everyone shows up as a card, and you send files or text to anyone (or everyone) in the room. Each room also has a group chat.

**Promises (shown in the app's About screen):**

- Free forever: no accounts, no ads, no paid tiers, no tracking.
- End-to-end encrypted: only the devices in the transfer can read files, filenames, text, and chat.
- Zero access: Bloop's server only introduces devices and passes along encrypted data it can't read. It stores no files, no messages, no contact lists.
- Works across different networks, including eduroam, VPNs, mobile data, and hotel or café Wi-Fi.
- Simple: choose files → choose who → send.

---

## 2. Platforms and distribution (all $0)

| Platform | Form | How it updates | Notes |
| --- | --- | --- | --- |
| iPhone / iPad | Installable web app (Add to Home Screen) | "New version ready — Update" banner from the service worker | No Apple developer account needed. Push notifications only work once installed to the Home Screen (iOS 16.4+), and only after the user taps a button to allow them. No Bluetooth in iOS web apps. |
| Android | Installable web app | Same banner | Same web app. |
| Any browser (Chrome, Edge, Brave, Firefox, Safari) | Web app at the Cloudflare URL | Same banner | Brave blocks the File System Access API (`showSaveFilePicker`, `showDirectoryPicker`), so saving must have a fallback (see Run 3, S1). |
| Windows, Mac, Linux | Desktop app (keep the current desktop shell) | Self-updates from GitHub Releases | Builds made free by GitHub Actions on a public repo. Unsigned builds show a Windows SmartScreen warning and a macOS "unidentified developer" warning. `RELEASING.md` and the download page must explain "More info → Run anyway" (Windows) and "Right-click → Open" (Mac). Signing costs money, so we don't. |

**Hosting:** Cloudflare free plan. Static web app plus a Worker with one Durable Object per room for signaling. On the free plan, going over a limit makes requests fail instead of billing, so there are no surprise charges.

---

## 3. How connections work

### 3.1 Signaling (the "introducer")

- A Cloudflare Worker plus one **Durable Object per room**, over WebSocket on port 443, using the WebSocket Hibernation API so idle rooms cost nothing.
- It passes along: join requests, device announcements (public key + display name, encrypted after the first handshake), WebRTC offers, answers, and ICE candidates.
- It never sees file contents, filenames, chat text, or text snippets. It logs nothing beyond what Cloudflare needs to run.
- Rooms disappear 10 minutes after the last person leaves.

### 3.2 The connection ladder (automatic, in this order)

1. **Direct, same network:** WebRTC host candidates (same Wi-Fi or Ethernet).
2. **Direct, different networks:** WebRTC with STUN hole punching (`stun.cloudflare.com`, free and unlimited).
3. **TURN relay over UDP**, then **TCP**, then **TLS on port 443**. Use Cloudflare Realtime TURN: the first 1,000 GB per month is free. The Worker mints short-lived TURN credentials per session, and the API key stays in a Worker secret, never in the client.
4. **Last resort, WebSocket relay through the room's Durable Object**, for networks that only allow HTTPS through a proxy. Data is app-layer encrypted (3.3), so the server still sees only ciphertext. Send chunks of 256 KB or less.
5. **Nothing works:** a clear message that says which step failed, offers Retry, and suggests a phone hotspot.

**Eduroam and campus Wi-Fi:** devices often can't see each other on the same network (client isolation), and UDP and unusual ports are often blocked. The ladder handles this: local discovery fails quickly, then TURN over TLS on 443 works. Test it at UMass on eduroam ↔ eduroam and eduroam ↔ home Wi-Fi.

**VPNs:** treated like a strict network. Often direct works over the VPN; otherwise TURN or TLS on 443.

**Free-cost guard:** if Cloudflare requires a payment method to enable TURN, skip TURN and use step 4 (the Durable Object relay, which stays on the free Workers plan). Add a `RELAY_MODE` setting (`turn` | `do-relay`) so it can be switched without code changes.

**Connection details:** a small chip on each device card shows `Direct · Local`, `Direct · Internet`, `Encrypted relay`, or `Bluetooth`. Tapping it shows a plain-language explanation. An optional "Direct only" setting refuses relays.

### 3.3 Encryption ("zero access")

- **Device identity:** on first launch each device creates a key pair with WebCrypto (ECDH P-256 for key agreement, ECDSA P-256 for signing; P-256 works in every target browser). Private keys are non-extractable and stored in IndexedDB. The desktop app uses the OS keychain where available.
- **Transport:** WebRTC data channels are already DTLS-encrypted end to end, even through TURN.
- **App-layer encryption on top (required):** every file chunk, text snippet, chat message, file request, and file list is encrypted with AES-256-GCM using keys derived (HKDF) from ECDH between the two devices' identity keys, with a fresh session key per transfer. This keeps the WebSocket relay fallback and any malicious signaling server blind.
- **Stopping a server from faking a device:** each device pair has a **safety code** (4 emoji + 6 digits) derived from both public keys, shown in the device's popup. "Mark as verified" saves it locally. If a verified device's key ever changes, block sending and show a warning until it's re-verified.
- **Join approval:** joining needs the room code *and* approval from the room host ("Alex's MacBook wants to join — Allow / Deny"). Hosts can lock the room. The Durable Object rate-limits code guesses (5 tries per minute per IP, 6-character codes with no look-alike letters, like `BLP-7K3Q`).
- **Group chat:** the app encrypts each message separately to every device in the room, using pairwise keys. Rooms are small, so this stays simple.
- **On the device:** history, nicknames, merges, achievements, and settings live only on the device in IndexedDB, with a "Clear history" button. Partial downloads stay encrypted until complete and verified.
- **Rules:** no custom crypto beyond WebCrypto primitives. No analytics, telemetry, or third-party scripts or CDNs at runtime. Strict Content-Security-Policy. Link previews are off.
- **What can still be seen (say it honestly in the About screen):** Cloudflare can see that devices connected, when, and roughly how much data moved. It can't see what.

### 3.4 Offline and Bluetooth (backup only, last phase)

- **Same Wi-Fi with no internet:** desktop app ↔ desktop app only, using mDNS discovery and a local WebSocket for signaling, with the same keys and encryption. The web app can't do this, because it needs the internet to reach signaling.
- **Bluetooth:** desktop app only (Mac ↔ Windows ↔ Linux), via native BLE. Text, links, and small files only; set the size cap after testing. Browsers can't do this: Web Bluetooth can't advertise, so browser ↔ browser is impossible, and iPhone web apps have no Bluetooth at all. Ship it behind an "Experimental" toggle.
- **Encrypted export (works with no live connection):** make an encrypted `.bloop` package for a verified device, using the `age` format (the `typage` library in the browser). Carry it on USB or send it any way you like. The outer filename is generic; the real names are inside.

---

## 4. Look and feel

**Direction: official, clear, and secure, with vibrant accents.** Think "trustworthy tool with personality", not "toy".

- **Base:** neutral surfaces (white / #0B0B10 dark), with one brand gradient (violet → electric blue) used only for primary actions, your own device, and connection lines.
- **Type:** Inter or the system font. Three sizes for most text: 28 (room title), 16 (body), 13 (meta). Medium weight for labels.
- **Grid:** 8-pt spacing, 12-px card radius, soft shadows. Lucide icons only.
- **Motion:** 150–250 ms ease-out. Big celebrations only for milestones. Respect `prefers-reduced-motion` and add a "Reduce effects" setting.
- **Accessibility:** WCAG AA contrast, full keyboard use, screen-reader labels, 44-px minimum touch targets.
- **Security cues:** a small lock and "End-to-end encrypted" in the room header; verified devices get a check badge. Calm, never alarming, except for key-change warnings.

**Room layout (must fit on one screen with no scrolling at 1366×768 and on iPhone, per Run 3, S4):**

```
┌──────────────────────────────────────────────────────────────┐
│ Bloop   Room BLP-7K3Q  [Copy] [QR]   🔒 E2E   [Lock] [Leave] │
├───────────────────────────────────────────┬──────────────────┤
│  PEOPLE CANVAS                            │  CHAT            │
│   (You) ════ Alex (2 devices) ─── Sam     │  messages…       │
│   connection lines + strength             │  [Show more]     │
│                                           │                  │
│  SEND BAR                                 │                  │
│  To: [Alex ▾ MacBook ✓ iPhone ✓] [All]    │                  │
│  [ Choose files ]   [ Type text to send ] │  [Message… ] [↑] │
│  FEED: recent transfers + snippets        │                  │
└───────────────────────────────────────────┴──────────────────┘
```

On phones, Chat becomes a tab beside "Files".

---

## 5. Feature list

**Must** = needed for version 1.0. **Should** = version 1.1. **Later** = only if time allows. Everything stays free and encrypted.

### 5.1 Rooms and people

| Feature | Priority | Details |
| --- | --- | --- |
| Create / join room by code | Must | 6-character code, Copy button, and a QR code. Joining from a link (`/r/BLP-7K3Q`) prefills the code. |
| Join approval + lock room | Must | See 3.3. |
| Person cards with popup | Must | Each person is a card; clicking it opens a clear popup listing their devices (name, OS icon, connection chip, safety code, Verify). |
| Rename (local nickname) | Must | Rename any person or device. Stored only on your device. |
| Merge devices under one name | Must | Drag one card onto another, or choose "Merge with…". The merged card shows the device count; clicking it expands the devices. Local only. Your own devices merge automatically after "Link my device" (QR scan). |
| Pick recipients: one, several, or all | Must | Per-device checkboxes inside the popup, a person-level toggle, and an "All" chip. **The selection stays** between sends (saved per room on your device). If there's only one other device, it's selected automatically. |
| Room chat | Must | Everyone in the room sees and sends messages. E2E encrypted. History exists only on devices that were present. |
| Show more for long text | Must | In chat and in the feed, collapse anything over 6 lines or 500 characters, with a "Show more / Show less" toggle. |

### 5.2 Sending

| Feature | Priority | Details |
| --- | --- | --- |
| Choose files / drag and drop | Must | Big "Choose files" button plus drag-drop anywhere. Any type, any size, multiple files. |
| Send text snippet | Must | Text typed in the main area becomes a "text to copy" card with a Copy button, never a chat message (Run 3, S3). |
| Clean filenames | Must | Decode `%28` and `+` and so on (Run 3, S1). |
| Accept selected files | Must | The receiver sees names and sizes (after the encrypted session starts), then picks which to download. Optional "Auto-accept from my verified devices". |
| Request a file | Must | Choose a person or device → "Request a file" + a short note → their screen shows a card with "Choose files to send". The request is encrypted and grants no access to browse their files. |
| Progress, pause, resume, retry | Must | Per-file progress and speed. Resume from verified chunks after sleep, a disconnect, or a network change. Verify every file with SHA-256 before it's available. |
| Big files saved straight to disk | Must | Stream to disk with the File System Access API where available. In Brave, Firefox, and Safari, fall back to a service-worker streamed download, with a blob download for small files. |
| Send folders | Should | Keep folder structure; reject unsafe paths (`..`, absolute paths); keep both copies when names collide. |
| Send this first | Should | Move a file to the front of the queue. |
| Delivery receipts + Send again | Should | "Saved ✓" per device; reuse a previous selection. History is local and clearable. |
| Bandwidth cap / pause on metered | Should | Local setting. |
| Save where I want | Should | Desktop app: default folder plus "Show in Finder / Explorer". |
| Rename for this transfer | Should | Changes the sent name only, not the name on disk. |
| Encrypted export (`.bloop`) | Should | See 3.4. |
| Guest pass | Later | One-use, expiring invite link for one transfer, app to app. |

### 5.3 Privacy tools (beside the selected file)

| Feature | Priority | Details |
| --- | --- | --- |
| Send a private copy | Should | Strip GPS and camera data from JPEG, PNG, and HEIC where supported; preview what was removed. Original kept. |
| Crop or cover before sending | Should | Crop, or cover with solid blocks (not blur), and flatten to a new image before sending. |
| Clean a link | Should | Remove known tracking parameters (`utm_*`, `fbclid`, `gclid` and so on) locally; show the domain; leave signed or unknown parameters alone. |
| Discreet notifications | Must | See 6. |
| Smaller copy (resize image or video) | Later | Convert on the device; show the output size first. |
| Contact sheet / video preview | Later | Send previews first; originals on request. |
| Pack a handoff (files + "start here" note) | Later | One delivery, all encrypted. |

---

## 6. Notifications: "You have a bloop!"

- **Settings → Notifications:** **All** (files, text, requests, chat), **Limited** (only things sent to you directly: files, text snippets, file requests, and chat messages that mention you), **None**. Default: Limited.
- **Discreet mode** (default on): lock screens show only "You have a bloop!" with no names or filenames. Details appear inside the app.
- **App open or in a background tab:** local notifications plus the in-app toast and sound.
- **App closed:** Web Push with VAPID keys from the Worker. The payload is encrypted (the Web Push standard), and the text is generic ("You have a bloop!"). On iPhone this works only after the web app is installed to the Home Screen and the user taps an "Allow notifications" button. Add that button to onboarding on iOS. Priority: Should.
- **Desktop app:** native OS notifications.
- **Badge** with the unread count where supported.

---

## 7. The bloop sound

Files supplied: `bloop.mp3` (main, 0.28 s, peak −1 dBFS), `bloop-soft.mp3` (8 dB quieter), `bloop.wav` (master). Put the MP3s in the app's static folder (for example `public/sounds/`).

- Play with the Web Audio API: decode once at startup so it's instant. Unlock audio on the first tap (an iOS requirement).
- **bloop.mp3:** file or text received, file request received, transfer finished.
- **bloop-soft.mp3:** chat message received, someone joins the room.
- No sound for your own actions, and at most one bloop per 1.5 s (group bursts).
- **Settings:** Sound on/off, volume, "Sounds only for Limited items". Respect the OS silent mode where the browser exposes it.
- Browsers and iOS web push can't play a custom notification sound. The bloop plays only while the app is open; the desktop app can use it for native notifications.

---

## 8. Connection lines, upgrades, and achievements

Everything here is counted and stored **only on your own device**. Nothing is sent to a server, and there are no leaderboards. It is shown on the people canvas and on a small "Achievements" page, and stays tasteful (see 4).

**Live connection line (time together in this room):** a line from your card to each person, which grows stronger the longer you stay connected.

| Time connected | Line style |
| --- | --- |
| 0–5 min | Thin dotted line |
| 5–30 min | Solid line |
| 30 min–2 h | Thicker line with a soft glow |
| 2 h+ | Double line with a slow pulse |

**Transfer upgrades (lifetime transfers between you and that person; one file or text snippet = 1):**

| Transfers | Upgrade | Look |
| --- | --- | --- |
| 10 | Thread | Brand-gradient line |
| 100 | Neon | Bright glow, a particle on each send |
| 1,000 | Laser | Sharp laser beam, flash on send |
| 10,000 | Plasma | Animated plasma beam |
| 100,000 | Ultra Laser | Absurd multi-beam laser with a sparkle burst on every send |

Show a one-time celebration (about 1.5 s, skippable) when an upgrade is reached. Your profile badge shows your highest total tier.

**Achievements (examples; keep about 15):** First Bloop, First Folder, Night Owl (a send after 2 a.m.), Globetrotter (worked over a relay on a strict network), Verified (verified 3 devices), Full House (5+ people in a room), 1 GB, 100 GB, and 1 TB moved, Requester (fulfilled 10 file requests), Marathon (in a room for 8 hours), plus each transfer tier.

---

## 9. Testing (every run)

**Browsers:** installed Chrome, Edge, Brave, and Firefox on Windows; Safari and Chrome on Mac; iPhone Safari both in the browser and installed to the Home Screen; the desktop app on Windows and Mac. Use real files picked from disk (Run 3, S6).

**Networks (manual checklist in `TESTING.md`, filled in by hand):**

| Test | Expected route |
| --- | --- |
| Same home Wi-Fi | Direct · Local |
| Home Wi-Fi ↔ phone on mobile data | Direct · Internet or relay |
| UMass eduroam ↔ home Wi-Fi | Relay (TLS 443) or direct |
| eduroam ↔ eduroam (same campus) | Relay (client isolation) |
| VPN on one side | Direct or relay |
| Phone hotspot | Direct |
| UDP blocked (simulate with a firewall rule) | TURN TLS 443 or DO relay |

**Add a Diagnostics page** (Settings → Connection test) that shows which ICE candidate types work, whether UDP is reachable, whether TURN/TLS works, and the chosen route. It runs locally and sends nothing.

**Sizes:** 1 KB, 50 MB, 2 GB, and 10 GB files; a folder with 500 files; filenames with spaces, emoji, `%`, `+`, and brackets.

**Security checks:** a test that modifies the signaling server to swap keys must trigger the safety-code warning. Relay traffic captured in a test must be ciphertext only.

---

## 10. Run plan

### Run 3: already written, run first (S1–S8)

Fix file sending in real browsers including Brave and iPhone, clean filenames, fix the stuck "Connecting…", split Files and Chat, fit the room on screen, installable app + desktop auto-update, real-browser test set, review, `MORNING.md`.

### Run 4: rooms, people, and secure connections

1. **Connection ladder:** Cloudflare TURN credentials minted by the Worker; UDP → TCP → TLS 443 order; DO WebSocket relay fallback; `RELAY_MODE` setting; connection chip on cards. *Check:* a transfer succeeds with UDP blocked in a test; the chip shows the right route.
2. **App-layer encryption + device identity keys + safety codes + key-change warning.** *Check:* the key-swap test triggers the warning; relay capture is ciphertext only.
3. **Room join approval, lock, rate limiting, link and QR join.** *Check:* a wrong-code flood is throttled; a locked room rejects joins.
4. **Person cards + popup + local rename + merge + "Link my device".** *Check:* merges survive a reload; nothing about nicknames reaches the server.
5. **Recipient picker:** per device, per person, All; selection stays; auto-select when there's only one device. *Check:* the selection is still there after a send and after a reload.
6. **Accept selected files + Request a file.** *Check:* a declined file is never transferred; a request leads to the chosen files arriving.
7. **Chat polish:** pairwise encryption, Show more / Show less in chat and feed. *Check:* a 2,000-character message collapses and expands.
8. Review, `PROGRESS.md`, `MORNING.md`.

### Run 5: look, sound, notifications, and achievements

1. **Design system pass** (section 4): tokens, type scale, colours, dark mode, Lucide icons, AA contrast. *Check:* screenshots at 1366×768 and iPhone size fit without scrolling.
2. **Bloop sound** (section 7). *Check:* plays on receive in Chrome, Brave, and iPhone after the first tap; obeys the settings.
3. **Notification settings** All / Limited / None + discreet mode + local notifications + badge. *Check:* Limited ignores chat without a mention.
4. **Web Push** (VAPID in the Worker, iOS "Allow" button). *Check:* a closed iPhone Home Screen app gets "You have a bloop!".
5. **Connection lines + transfer upgrades** (section 8), with Reduce effects. *Check:* counters live only in IndexedDB; tiers show correctly when counts are seeded in a test.
6. **Achievements page.**
7. **Onboarding** (3 screens max): what Bloop is, the encryption promise, the iPhone install hint.
8. Review, `PROGRESS.md`, `MORNING.md`.

### Run 6: reliability and everyday tools

1. **Pause / resume / retry** across sleep and network changes; SHA-256 verify. *Check:* pulling Wi-Fi mid-transfer of a 2 GB file resumes and verifies.
2. **Streaming to disk + Brave / Firefox / Safari fallbacks** for 10 GB files. *Check:* memory stays under 500 MB during a 10 GB transfer.
3. **Folder send** with safe paths and name-collision handling.
4. **Send this first, delivery receipts, Send again, rename for this transfer.**
5. **Privacy tools:** private copy (EXIF strip), crop and cover, clean a link.
6. **Bandwidth cap; save location** (desktop).
7. **Diagnostics page.**
8. Review, `PROGRESS.md`, `MORNING.md`.

### Run 7: offline, extras, and release prep

1. **Encrypted export / import** (`.bloop`, age format).
2. **Desktop LAN mode** with no internet (mDNS + local signaling).
3. **Bluetooth (desktop, experimental toggle):** text, links, and files up to the tested cap.
4. **Guest pass** (if time allows).
5. **About / Transparency screen** (promises + what Cloudflare can see), open-source licence, privacy page.
6. **`RELEASING.md`:** GitHub repo, Cloudflare deploy, first release, unsigned-app install instructions.
7. Full test checklist, then `MORNING.md`.

### Then, by hand

1. Create a free GitHub account and repo, and push the code.
2. Deploy to Cloudflare (free): the web app + Worker + Durable Objects; add the TURN key and VAPID keys as secrets.
3. Publish the first GitHub Release; check that desktop auto-update works from an older build.
4. Fill in `TESTING.md` on campus (eduroam) and at home.

---

## 11. Not doing (keeps it simple and free)

- App Store or paid code signing.
- Accounts, phone numbers, or email sign-up.
- Storing files or chat on any server.
- Public rooms or discovery of strangers.
- Analytics, ads, crash reporting to third parties, or cloud AI features.
- Payments, tokens, or premium tiers.
