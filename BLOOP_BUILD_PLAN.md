# Bloop: vision and build plan

Written 24 December 2026, for an AI coding agent that will finish Bloop. Read all of it before changing anything. Updated 27 December 2026 for 0.6.0 and the unreleased 0.7.0 to 1.0.0 work.

**Where it stands.** The code for Stages 0 to 4 is built and passes its automated checks. It ships as **0.6.0**, not 0.5.0, which was never released. The device tests in `DEVICE_TESTS.md` passed on 0.6.0-rc.1. The rest of Stage 5 is left. 0.7.0 to 1.0.0 are built on local branches and not released (section 8). `SPEC.md` says how Bloop behaves, by version; where the stages below planned something else, `SPEC.md` is right.

**How to read the labels**

- **[Owner]** The owner asked for this. Do not change it.
- **[Built]** Already in the code. Keep it working.
- **[Default]** A choice made in this plan to fill a gap. Follow it unless the owner says otherwise.
- **[Ask]** Only the owner can decide or do it. Section 11 lists them all.

---

## 1. The vision

**Bloop moves files between devices, quickly and privately, and stays out of the way.**

It is a humble, fast, zero-account, end-to-end encrypted file transfer app that feels effortless on first launch. **[Owner]**

It is **not** a cloud drive, a social network, a dashboard, or a maze of settings. **[Owner]**

### The rule for every change

A change must improve at least one of these, or it does not go in: **[Owner]**

1. **Clarity**: people understand what is happening.
2. **Reliability**: the file arrives, whole, every time.
3. **Time to delivery**: less time from opening the app to the file being there.

Prefer removing to adding. No onboarding tours, no extra configuration, no visual clutter. Deeper features must be optional and invisible to people who do not want them.

### What the owner wants

| # | In the owner's terms | State |
|---|---|---|
| V1 | Start a transfer from the phone | Built; not tried on an iPhone |
| V2 | The phone version is a web app you install; phone transfers going through the web is fine | Built; not tried on an iPhone |
| V3 | Files never just appear: there is an accept step | Built |
| V4 | Direct delivery to your own devices | Built |
| V5 | Direct delivery to someone you trust who is away and can't press Accept | Built |
| V6 | Pairing with a short, simple, very secure code | Built; library not independently reviewed |
| V7 | Received files are clear in the app | Built |
| V8 | Optional history that shows what was in a transfer, helping you prepare and send again | Built |
| V9 | Check what files are before downloading them | Built |
| V10 | Simple, clear messages in the app | Built |
| V11 | Very fast and very secure between any two networks in the world | Secure: built. Fast: direct routes, and `bloop/2`; public relays stay slow |

### Older ideas that no longer apply

Earlier documents and an older version of `main` describe a much bigger Bloop: chat rooms, games, Tor and Nostr routing, Wi-Fi Direct, off-grid radio, an "Optical Workbench" interface, deduplicating archives. **The vision above replaces them.** Do not build them, and do not treat those documents as requirements.

---

## 2. Rules for the agent

1. **Look before writing.** Reuse what exists. Section 4 maps the code.
2. **Check the working tree first.** Run `git status`, and confirm with the owner that no other session is active before editing.
3. **Never discard uncommitted work you did not make.**
4. **Keep 0.7.0 work off the release branch.** 0.6.0 is finished on `codex/0.6.0-rc`; releases ship from `codex/desktop-preview`.
5. **Commit, push and release only when the owner says so.**
6. **Do not stop the owner's running Bloop**, and do not touch its data folder. For test builds set `BLOOP_DATA_NAME` at compile time and use a different app identifier.
7. **Keep `bloop/1` compatible** with released version 0.4.2 (section 5).
8. **No new dependency** without stating why the current ones cannot do the job.
9. **Never claim something works on a device you did not test it on.** Say "not tested on Windows" or "not tested on an iPhone".
10. **Finish each stage, with its checks passing, before starting the next.** Fix anything that breaks trust (lost files, ignored cancels, silent failures) before anything else.
11. **Every failure a person sees** gets a plain sentence and one action. No error codes, no jargon.
12. If reality contradicts this plan, trust the code, tell the owner, and update this file.

The owner has **one Apple silicon Mac, one Windows PC and one iPhone**. Write test steps for exactly those. Ship a Windows test build with every Mac test build.

---

## 3. How Bloop behaves

This section is the specification. If the code differs, the code needs fixing, unless a label says otherwise.

### 3.1 Who may send what

| Sender | Before | When it arrives |
|---|---|---|
| **My own device** | Saved without asking [Built] | Quiet notice: "Alex's PC sent you 3 files" |
| **Saved friend** (default) | Ask. Show name, message, file list, sizes, program warning [Built] | Same notice |
| **Saved friend, "Hold files when I'm away"** | Received into a private holding area, **not** the save folder [Stage 2] | "Maya sent 12 photos. Keep or delete?" |
| **Stranger** | Ask. One open request each, three in total, with Block [Built] | Same notice |
| **Blocked**, or a stranger when "Only saved devices" is on | Declined silently [Built] | Nothing |

Invariants:

- Nothing reaches the save folder without either an Accept or an explicit earlier choice for that device.
- **Every arrival produces a named notice and a history entry**, whatever the trust level.
- Trust is tied to the device's full public key, never to its name.
- "Is it your own computer?" is asked once, when pairing. The safe answer ("No, ask me each time") is the highlighted one.

### 3.2 Pairing [Built]

- One device shows `4821-violet-lantern-moss`; the other types it. Both are then saved, on any network.
- The number selects a temporary meeting address. **The words never leave either device**: they feed a SPAKE2 exchange bound to that one TLS session. Identities are exchanged only after both sides prove they hold the same words.
- 256 words, three per code: 1 in 16.7 million per guess. A code ends after a match, three wrong tries, 10 minutes, or closing the screen.
- Typing is forgiving: capitals, spaces and commas are fine. An unknown word is named in the error.
- Do not weaken any of these numbers. Do not log codes.

### 3.3 Sending

- Drop, paste, pick files, pick folders, or write text. Then choose a device. An optional message goes along.
- Unsendable items (links, unreadable files) are skipped and listed. **One bad file never fails the batch.**
- If the other device is off, the send waits and is retried automatically, including after a restart of the sender. The original must stay in place. There is no cloud copy.
- Progress is honest: preparing, connecting, waiting for acceptance, transferring with speed and time left, stalled, checking, done.

### 3.4 Receiving

- Default folder: `Downloads/Bloop`. "Show in folder" is one click away.
- **Never overwrite.** A different file with the same name becomes `photo (2).jpg`.
- Data is written to a `.part` file and renamed only after the full hash matches.
- Every received file gets the system's download mark (macOS quarantine, Windows Mark of the Web), even from your own devices.
- A transfer that cannot fit on the disk is refused before it starts.
- The original modification date is kept. The "program" permission is kept only from your own devices.

### 3.5 Cancel, failure and resume

- **Cancel is final** on both sides. It stops the network, removes partial files, and never restarts. Files already finished stay.
- A lost connection resumes by itself from the last verified chunk.
- Failure states the reason on **both** devices. Retry sends only what is missing.
- No movement for 3 seconds shows as stalled, not as a frozen speed.

### 3.6 Interface

- One main screen: a drop area, "Send to" with your devices, whatever is moving, and one collapsed history line. Nothing else by default.
- System font; monospaced digits for sizes and speeds; blue only for primary actions, focus and active progress; hairlines; targets of at least 40 px; light, dark and "same as computer".
- Design tokens are in `ui/tokens.css`. Use them on the phone too. Do not invent a second visual style.
- Fully usable by keyboard. Visible focus. Every icon button labelled. Respects reduced motion. Text contrast at WCAG AA.
- Avoid these words on main screens: ticket, relay, safety ID, peer, endpoint, manifest, node.

---

## 4. What exists

### 4.1 Layout

| Path | What it is |
|---|---|
| `crates/protocol` | Messages, file list rules, pairing exchange, device codes, browser packet channel. Shared by desktop and phone. |
| `crates/transfer-core` | The desktop engine: `Node`, jobs, send, receive, resume, history, discovery, reachability |
| `crates/transfer-core/src/direct.rs` | The computer's side of the direct phone channel (WebRTC through `str0m`). |
| `crates/phone` | The engine compiled for browsers (WebAssembly). |
| `web/` | The phone web app's TypeScript. |
| `crates/web-bridge` | The older phone page: plain HTTP on the local network, `phone.html` |
| `crates/transfer-cli` | The `bloop` command: `send`, `receive`, `nearby`, `doctor`, `watch` |
| `src-tauri/src/main.rs` | Tauri 2 shell: settings, tray, notifications, updater, and one `command(op, value, paths)` entry point |
| `ui/main.tsx`, `ui/tokens.css` | React 19 desktop interface. Moving transfers push their progress; the rest comes from `snapshot` |
| `scripts/` | Packaging, release, Finder and Explorer integration |
| `AUDIT_REPORT.md` | December audit: evidence and reasoning behind most decisions here |
| branch `claude/iphone-spike`, folder `ios-spike/` | A throwaway native iPhone test. Reference only |

`PRODUCT.md`, `SPEC.md` and `DESIGN.md` describe 0.6.0, and mark what came later.

### 4.2 State on 27 December 2026

- **Released:** 0.6.0, from `codex/desktop-preview`. The device tests passed on 0.6.0-rc.1. The published installers and the in-app update from 0.4.2 have not been tried.
- **Not released:** 0.7.0 to 1.0.0, on local branches (section 8).
- **Phone app address:** `https://subasio-api.github.io/bloop/`, published by `.github/workflows/pages.yml` once Pages is turned on in the repository's settings.
- **Test builds** are named "Bloop RC", with their own identifier and data folder.

### 4.3 Stack

Rust 2024 edition, tokio, **iroh 1.7** (QUIC, hole punching, relays), BLAKE3, zstd, postcard, SPAKE2, Tauri 2, React 19, Vite 7, TypeScript 5.9. Node 22.12 or later.

---

## 5. Protocol contract

### 5.1 Channels

| ALPN | Use |
|---|---|
| `bloop/2` | Transfers between computers from 0.6.0 on (see `SPEC.md`) |
| `bloop/1` | Transfers with 0.4.2 and with phones |
| `bloop/presence/1` | "Are you there?" An authenticated handshake, nothing more |
| `bloop/pair/1` | Pairing, on a throwaway endpoint |
| `bloop/direct/1` | A saved phone asks the computer for a direct WebRTC channel |

### 5.2 A transfer over `bloop/1`

1. The sender opens a stream and sends `Hello::Offer(Manifest)` followed by `Extra`. Each message has a `u32` length in front and a 16 MB limit.
2. The receiver answers `1` (accepted) or `0` (declined).
3. **The receiver pulls each file**: it opens a stream with the file index (`u32`) and start offset (`u64`, a multiple of 1 MiB or the file size).
4. The sender streams frames: `u32` length, 32-byte BLAKE3 of the plain chunk, then the bytes, zstd-compressed only when that is smaller.
5. The receiver checks every chunk, then the whole file, then renames it into place.
6. The receiver sends `2` when done; the sender answers `2`.

Connections close with a reason: `10` cancelled, `11` failed (with text), `12` busy. Limits: 50,000 entries, names up to 4,096 bytes, no absolute or parent paths, no duplicate names ignoring case.

### 5.3 How to extend it safely

`bloop/1` must keep working with 0.4.2, which ignores bytes after the message it expects.

- **Never add, remove or reorder fields** in `Entry`, `Manifest`, `Hello` or `Extra`. postcard has no field names: a reader that expects one more field fails, and today that would silently drop the message and dates.
- **To add data, append a new struct after `Extra`** and read it with a default when absent. Stages 2 and 3 need this once: call it `More`. **[Default]**
- Treat everything received as hostile: bound lengths, strip control characters, validate counts.
- Commit byte fixtures of real 0.4.2 and 0.5 messages, with tests that read them.

---

## 6. Stage 0: a clean starting point

1. Confirm no other session is working here. Read `git status` and `git diff`.
2. Install tools: `rustup target add wasm32-unknown-unknown`, `rustup component add llvm-tools`, and `wasm-bindgen-cli` **exactly 0.2.130** (it must match `crates/phone/Cargo.toml`).
3. Run every check in section 10. Record what fails before you change anything.
4. Review the uncommitted `protocol` split. It must be a pure move for the desktop: same bytes on the wire, same tests passing.

**Done when** all native checks pass, `crates/phone` compiles for WebAssembly, and the owner has been shown the result and asked about committing it.

---

## 7. The stages

### Stage 1: the phone web app (V1, V2)

**Goal:** from the iPhone's Home Screen, open Bloop, pick photos, tap a computer, done. The other direction works while Bloop is open on the phone.

**Design.** The phone is an ordinary paired device with its own identity, speaking `bloop/1`. Browsers cannot open normal network sockets, so the first contact goes through an encrypted relay. The two devices then agree on a WebRTC data channel, and the same encrypted QUIC connection moves onto it. The relay stays as the spare. Keep this design: **the public relays are far too slow to be the main path** (Stage 4).

**Already drafted, not proven end to end:** the browser engine (pair, send, receive, cancel, resume within one visit), the computer's side of the channel, storage in the browser's private file system through a worker, automatic reconnect. Verify it before building on it.

**To build**

1. **Prove it first.** Real desktop engine and real browser: pair, send 100 MB each way, byte-identical, route "Direct". Drop the channel mid-transfer: it continues over the relay or resumes. If this cannot be made to work, stop and tell the owner.
2. **`build:web` in `package.json`.** `scripts/build-web.sh` calls it, and it does not exist yet. Add a TypeScript config, `index.html`, and generated output to `.gitignore` (`web/dist`, `web/engine`).
3. **The page.** One screen, using the desktop's design tokens:
   - Not installed: how to add it to the Home Screen, with a smaller "Use it here" option.
   - No computers: one field, "Type the code shown on your computer".
   - Computers: large buttons with name and state (Direct, Relay, Looking, Away).
   - Send: choose files or write text, optional message, tap the computer. Also accept tapping the computer first.
   - Request: who, message, file list, sizes, Accept, Decline.
   - Progress with speed, time left and Cancel. Clear endings, with Retry on failure.
   - Received: **Save** opens the system share sheet (`navigator.share` with files), so photos can go to Photos. Fall back to a download link. Keep files until saved or dismissed.
   - Remove a computer.
4. **Installable.** Web manifest, icons including the Apple touch icon, standalone display, safe-area spacing, theme colours, and a service worker that caches the app itself. An update must never interrupt a transfer: apply it on the next launch.
5. **Desktop: "Connect a phone".** Replace the "Phone & browser" button with a screen showing a QR code of the web address, the pairing code beside it, and two lines of steps. Use the existing pairing flow. Phones appear under "Send to" with a phone icon; nothing assumes a saved device is a computer.
6. **The old HTTP page** moves to that screen as "Phone without internet", with its unencrypted warning. It is the only way when there is no internet, because the web app needs a relay for first contact. **[Default]** Remove it later if the owner never uses it.
7. **Keep the screen awake** during transfers (Screen Wake Lock) where available.
8. **Security.** Strict content security policy, no third-party scripts, fonts or analytics. Never put a pairing code or key in a web address. Accept transfers only from saved computers.
9. **Hosting [Owner, 26 December 2026].** GitHub Pages, free, at `https://subasio-api.github.io/bloop/`, for good. Changing the address unpairs every phone. Browser storage belongs to the whole host, so any other page published at `subasio-api.github.io` could read a phone's identity: publish nothing untrusted there. Everything Bloop stores is named `bloop`.
10. **Deployment** by a manual or tagged GitHub workflow, with pinned tool versions.

**Limits to state honestly in the interface and README**

- iOS pauses a web page when you leave it or lock the phone. **Keep Bloop on screen while files move.** When you return, it reconnects and continues.
- Nothing arrives while Bloop is closed on the phone. The computer keeps the send queued and delivers it when Bloop opens.
- iOS does not offer web apps in the share sheet. People open Bloop and pick the photos there.
- The Home Screen app and Safari keep separate data, so **pair inside the installed app**.
- iOS may convert photos when they are picked. Do not promise original quality until it is checked on the iPhone.
- Whoever controls the web address controls the code the phone runs. File contents never pass through that site, but this is a weaker guarantee than the signed desktop app.

**Done when**

- [ ] The proof in step 1 is an automated test running the real desktop engine and a real browser.
- [ ] On the real iPhone, installed from the Home Screen: pair in under 60 seconds; send 20 photos and one video of at least 1 GB; receive a photo and save it to Photos.
- [ ] Works on the same Wi-Fi, and with the iPhone on mobile data.
- [ ] Lock the phone mid-transfer, unlock it: the transfer continues without starting over.
- [ ] Cancel from either side is final and leaves nothing behind on either device.
- [ ] After a phone restart and an app update, the pairing is still there.
- [ ] 1 GB received does not hold 1 GB in memory.

### Stage 2: finish consent and preview (V5, V9)

**2a. Hold files when I'm away**

- A per-friend choice in Devices, off by default: "Hold files when I'm away". Text: "They wait inside Bloop until you keep or delete them."
- If a request from that friend is unanswered for 60 seconds, accept it into a holding folder inside Bloop's data folder. Accept and Decline still work before then. **[Default]**
- Same hashing, `.part`, download-mark and no-overwrite rules. Default limit: 5 GB in total, and always leave 10% of the disk free. Beyond that the request simply stays open. **[Default]**
- Show "Maya sent 12 photos while you were away", the file list, **Keep** and **Delete**. Keep moves files to the save folder; across disks, copy, verify, then remove. Delete needs one confirmation.
- Never delete held files automatically. Survive restarts and crashes, including one during Keep.

**2b. Choose which files to take**

- A checkbox per file in the request, all ticked. The button reads "Accept 5 of 8".
- Because the receiver pulls files by index, **unticked files are simply never requested**, so this works with 0.4.2 too.
- Save the choice with the approval so that a reconnect or restart keeps it. The approval is currently a file holding only the folder path; keep reading that old form.
- The sender shows "Took 5 of 8 files", not a failure.
- The request list currently shows at most 500 files. Files beyond that follow "accept all", and the text must say so.

**2c. Thumbnails**

- Between saved devices only, for JPEG, PNG and WebP: up to 12 images, 256 px, 24 KB each, sent in `More`. **[Default]**
- Strangers never send or receive them. Show them only after checking type and size. Do not store them in history.
- If making thumbnails would delay the send, send without them.

**Done when** automated tests cover: hold, keep, delete, limit reached, crash during keep, restart with held files; partial acceptance with a reconnect in the middle; partial acceptance against a 0.4.2 sender; a malicious thumbnail that is oversized, the wrong type, or from a stranger.

### Stage 3: notes and useful history (V8, V10)

**Notes, not chat.** The owner asked for a simple, clear messaging system. Deliver it as notes. **[Default]**

- "Write text" sends a note of up to 1,000 characters. It appears in Bloop and in the notification, with **Copy**, and with **Open** if it is a web link. No text file is created in Downloads.
- On the wire: a one-file transfer containing the text, with a "this is a note" flag in `More`. Version 0.4.2 still receives a text file. Longer text stays a file.
- A note from a saved device appears without an Accept step, at most 10 a minute from each. A stranger's note is an ordinary request.
- A small reply field under a received note. **No** read receipts, typing indicators, unread counts or groups.
- Render notes as plain text only.

**History**

- Each entry can be opened to show its files and sizes (store up to 200 names).
- **Send again**: stages the original files if they still exist and names any that do not.
- **Remove** a single entry. Removing history never deletes files.
- Filter by device from the device's menu. This doubles as "everything between me and Maya", notes included.
- One search field, shown only with more than 20 entries.
- Keep: one collapsed line by default, 100 entries, "Keep transfer history" off means nothing on disk.
- **Do not build** tags, collections, folders or an organiser.

**Done when** a note goes Mac to Windows to iPhone and back; an old `history.json` still opens; and tests cover note limits, control characters, and Send again with a missing file.

### Stage 4: fast on any network (V11)

What was measured on this Mac. These are not promises:

| Route | Speed |
|---|---|
| Direct, large file, both ends on one Mac | usually 93 to 135 MB/s, sometimes 30 to 37 (cause unknown) |
| 2,001 small files, both ends on one Mac | 4.3 s, down from 22 s |
| Public relay, 22 December | 0.12 MB/s |
| Public relay, 24 December | about 0.05 MB/s, then stalling; the same network's plain upload ran at 15.7 MB/s |

**Conclusion: security is solved, and direct speed is good. The relay is the weak point.** iroh's own documentation says its public relays are rate limited, come with no guarantees, and are meant for development and testing. No amount of tuning in this repository fixes that.

1. **Let Bloop use its own relay.** `allowed_relay` in `crates/protocol/src/routes.rs` accepts only iroh's defaults. Add a compile-time list of Bloop relays, used first, with the public ones as fallback. Desktop and phone must use the same list. Never accept a relay address just because another device supplied it.
2. **Prepare the server, don't buy it.** A folder with configuration and a short guide for the open-source `iroh-relay`: HTTPS, limits, health check, updates, no content or address logging beyond what operation needs. Running it costs money. **[Ask]**
3. **Say which route is in use.** "Direct" or "Relay (slower)". When a large send is stuck on a relay, suggest being on the same Wi-Fi or a hotspot.
4. **Measure real direct success** by hand on the owner's devices: same Wi-Fi, home to mobile data, campus Wi-Fi. No telemetry.
5. **Find the cause of the slow direct runs** before tuning anything. Leave congestion control alone: on the older branch the BBR option was far slower.

**Done when** a custom relay works in an automated test with a locally run `iroh-relay`, on desktop and phone; and, if the owner provides a server, 1 GB crosses it in minutes with direct routes blocked.

### Stage 5: calm, complete and honest

1. **Walk every screen in every state**: empty, dragging, preparing, waiting, moving, stalled, done, failed. Desktop at 660 × 600 and larger, phone at 375 px, light and dark. Fix anything confusing.
2. **Remove what isn't earning its place.** Groups and device colours exist but the owner has few devices. Ask before removing either: they may be in use. **[Ask]**
3. **Accessibility**: whole flows by keyboard, VoiceOver on Mac and iPhone, 200% text, contrast.
4. **Rewrite** README, PRODUCT, SPEC and DESIGN to match reality. Update `scripts/Windows.txt`.
5. **Security pass** over pairing, the phone engine, path handling and the holding folder. Do not call Bloop "very secure" publicly until someone independent has reviewed the `spake2` library and how Bloop uses it. **[Ask]**

### Stage 6: prove it and release 0.6.0

1. Build Mac and Windows test versions with a separate identity. Run section 9 on the owner's devices.
2. Fix what fails. Repeat the affected rows.
3. Check an update from 0.4.2 to 0.6.0 on a copy of a data folder: devices, trust, settings, history and queued sends all survive.
4. Write `ui/changes.json` in plain words.
5. Release with `npm run ship -- 0.6.0`, following `RELEASING.md`, **only when the owner says so**. Publish the phone app first, by running "Publish phone app" on GitHub; pushing the `v0.6.0` tag publishes it again.
6. **Mac notarization and Windows signing [Ask].** Without an Apple Developer membership, friends must approve Bloop in System Settings. Prepare the build settings so that adding the certificate is one step.

---

## 8. Not in scope

Accounts, cloud storage, sending to someone whose computer is off by storing the file elsewhere, group chats, rooms, contacts sync, telemetry, ads, an organiser, Tor, Bluetooth, Wi-Fi Direct, a native iPhone or Android app, and a "boost" switch. Propose these only if the owner raises them.

Web push was on this list because it was thought to need a server. The owner has since asked for it for 0.7.0, without one: a computer calls the phone's notification service itself, with no content, and it is off by default. See `SPEC.md`.

**About a native iPhone app:** the web app was chosen because it avoids the yearly Apple membership and weekly reinstalls. A native app is the only way to get the share sheet and possibly background sending. Reconsider it only if the owner finds the web app's limits too annoying.

### Roadmap: 0.7.0 and later

The owner has since asked for more, after 0.6.0 and never inside it. All four are built, on local branches that each contain the one before. None is released, and none has been tried on real devices.

| Version | Branch | What | Still needed before release |
|---|---|---|---|
| 0.7.0 | `feat/0.7.0-message` | **Message**: encrypted messages between trusted friends | `DEVICE_TESTS.md` 0.7.0 rows, deleting a conversation, the Mac signing certificate |
| 0.8.0 | `feat/0.8.0-reach` | **Reach Policy and Pulse**: rules for what your own devices may ask of each other, their status, signed commands | A real phone and passkey; the shortcut and tray; Windows and Linux runs |
| 0.9.0 | `feat/0.9.0-interact` | **Interact Voice and Unified Screen (Glass)** | Real microphones, windows, input, two computers, an iPhone, Windows |
| 1.0.0 | `feat/1.0.0-pilot` | **Reach Pilot**: an agent the person already uses reads windows and acts only on what they sign on their phone. Also the relay folder | A real agent, window and phone; Windows and Linux; building the relay container |

On a Mac the key to stored messages is an owner-only file beside Bloop's identity, not a keychain item: without an Apple team ID, macOS ties a keychain item to one build and would ask for a password after every update. On Windows it is in the system credential store. The file protects a copied database, not against someone who can already read the user's files; say so wherever this is described. **[Owner, 26 December 2026]**

The app on these branches already offers the switches, off at first. Do not release a version whose row above is still open without the owner's say.

---

## 9. Real-device test sheet

Use a small text file, a 2 GB or larger file, and a nested folder of at least 500 small files. Compare hashes, not appearances.

| # | Test | Passes when |
|---|---|---|
| 1 | Pair Mac and Windows by code on the same Wi-Fi | Under 30 seconds; both saved |
| 2 | Pair with one device on mobile data | Works; no codes other than the short one |
| 3 | Wrong words three times | The code ends, with a clear message |
| 4 | Send all three samples in both directions | Hashes match; dates kept |
| 5 | Cancel from the sender, then from the receiver, 10 times each | Never restarts; no `.part` files left |
| 6 | Switch Wi-Fi during the large file | Continues from where it was |
| 7 | Close the laptop lid during a transfer, reopen | Continues, or says plainly what happened |
| 8 | Send while the other computer is off, then start it | Arrives without touching the sender |
| 9 | Send a file whose name already exists | Both files kept |
| 10 | Send a program from a friend's device | Warning before; the system checks it when first opened |
| 11 | Fill the receiving disk | Refused before starting |
| 12 | Friend sends while you are away, with holding on | Held; Keep and Delete both work |
| 13 | iPhone: everything under Stage 1 "Done when" | All pass |
| 14 | Campus or other filtered Wi-Fi | Connects; note route and speed |
| 15 | Bloop hidden in the tray, a request arrives | A notification with the sender's name |
| 16 | Someone new to Bloop, no help given | Sends a file within about 15 seconds of opening it, once paired |

Record device, version, network, route and result for each row in `docs/audit/`.

---

## 10. Checks to run

```sh
npm ci
npm run build
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --no-fail-fast
sh scripts/build-web.sh
npm run test:pages
npm run test:e2e
```

Tests needing the internet are ignored by default. Run them deliberately:

```sh
cargo test --workspace --locked -- --ignored --nocapture
```

- GitHub's checks run on Windows and Linux: its Mac machines repeatedly failed to start for this repository. **Run the Mac checks locally.**
- `crates/transfer-core/tests/lifecycle.rs` guards the trust rules: cancel, clashes, resume, strangers, disk space, history. **Never weaken a test there to make a change pass.**
- Every bug fixed gets a test that failed before the fix.

---

## 11. What only the owner can decide

Work is not blocked by these except where stated.

| # | Decision | Needed for | Recommendation |
|---|---|---|---|
| 1 | Permanent web address for the phone app | Decided | GitHub Pages: `https://subasio-api.github.io/bloop/` |
| 2 | A relay server (monthly cost) | Fast transfers when no direct route exists | First run test rows 2 and 14. Pay only if transfers often use the relay |
| 3 | Apple Developer membership (99 USD a year) | Mac app opening without a warning | Yes, before sharing with many friends |
| 4 | Windows signing certificate (yearly cost) | Fewer Windows warnings | Later |
| 5 | Independent review of the pairing code | Calling Bloop "very secure" in public | Before any wide launch |
| 6 | Remove groups and device colours? | Stage 5 | Remove if unused |
| 7 | Every commit, push and release | Always | Ask each time |

---

## 12. When Bloop is complete

- [ ] V1 to V11 in section 1 all work, and every row in section 9 has passed on the owner's own devices.
- [ ] No known way to lose, damage or overwrite a file, or to ignore a Cancel.
- [ ] Nothing arrives without the person knowing who sent it.
- [ ] A new person can send a file without instructions.
- [ ] Every limit is stated plainly in the app or README.
- [ ] The main screen has no more on it than it does today.

## 13. Instructions to paste with this file

> Read BLOOP_BUILD_PLAN.md completely, then AUDIT_REPORT.md. Start at Stage 0 and work through the stages in order. Before each stage, inspect the relevant code and tell me in a few lines what you will change. After each stage, run every check in section 10, tick off its "Done when" list with evidence, and tell me what you could not test. Ask before committing, pushing, publishing or deleting. Do not add anything the plan does not ask for.
