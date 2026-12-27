# Bloop audit

22 December 2026 · v0.4.2 · branch `codex/desktop-preview` at `4b97a21`

## The short version

**The byte path is sound. What surrounds it is not.** I found no way to corrupt a file: every chunk and every finished file is hash-checked, and files only appear under their real name after passing. But Bloop does not reliably respect a person's decisions. Cancel can be ignored, one awkward file sinks a whole batch, and files can arrive without anyone being told.

Three things matter most:

1. **Fix five trust bugs first** (P0). None needs a new feature.
2. **Most of the pairing answer is already written.** Your `main` branch (0.2.0) has short codes like `7-purple-lantern`, with tests. The current app was started separately and lost them. Port that instead of inventing something.
3. **"Any network, high speed" depends on infrastructure, not tuning.** When two devices can't connect directly, Bloop falls back to free public relays. I measured 0.12 MB/s there. No code change in this repo fixes that; your own relay does.

### How this was checked

| Method | Coverage |
|---|---|
| Read | All of the Rust, UI and phone page source on this branch; selected parts of `main` |
| Ran | The existing suite: all pass, one network test ignored by design |
| Reproduced | Failures between two real Bloop engines on one Mac ([`lifecycle.rs`](crates/transfer-core/tests/lifecycle.rs)) |
| Looked at | The built UI with simulated engine states, and the real phone page at 390 px |
| **Not tested** | Two physical computers, Windows, a real iPhone, real roaming or sleep, screen readers |

Labels: **[ran]** I saw it happen. **[code]** follows from reading the source. **[screen]** seen in the interface.

---

## Your notes, answered

| Your note | What is actually happening | Where |
|---|---|---|
| Can't start a Bloop from the phone | True by design. The phone is a web page the computer has to open first. There is no phone app on this branch. | [Phone](#4-phone) |
| Files just pop up in my folder | Accept does exist, but it is skipped in three cases: a trusted sender, a repeat of an approved transfer, and **every phone upload**. This Mac has one saved device, and one trusted device. | P0-4, [Consent](#1-consent) |
| Pairing code is far too long | The code saved on this Mac is 84 characters; one with more addresses reaches about 200. Each person must send theirs to the other, through some other app. | [Pairing](#2-pairing) |
| Received files should be clear; history | History lives in memory and disappears on quit. It shows no sender, no date and no file list, and isn't in time order. | P1-3, [History](#3-history-and-preview) |
| Check files before downloading | The receiver already has every name and size before accepting. The UI shows only the first name. | P1-1 |
| Messaging | Worth doing as notes, not as chat. | [Messaging](#5-messaging) |
| Fast and secure across the world | Secure: yes. Fast: only when a direct connection forms. | [Speed](#6-speed-on-any-network) |

---

## P0: Trust and brokenness

> **Status, 22 December 2026:** all five are fixed. The findings below describe v0.4.2, before the fixes. The reproductions are now regression tests in [`lifecycle.rs`](crates/transfer-core/tests/lifecycle.rs). Not yet checked: a Windows run, notifications in the installed app, and a real iPhone.

### P0-1 · Cancel does not always cancel **[ran]**

The receiver pressed Cancel mid-transfer. In **8 of 20 runs the transfer restarted by itself**, and in 5 the whole file had been delivered within five seconds.

- **Why:** cancelling only drops the connection. If the sender notices the drop before it sees the read error, it treats it as bad Wi-Fi and retries (`crates/transfer-core/src/wire.rs:137-171`). The receiver then finds the approval it saved earlier and accepts silently (`wire.rs:286-288`). That approval is deleted only on success (`wire.rs:338`).
- **Also:** cancelling leaves the partial `.part` file in Downloads. When the *sender* cancels, the receiver sees "Failed: connection lost".
- **Fix:** send an explicit "cancelled" reason and treat it as final on both sides. Delete the approval. On cancel, remove the partial file, or keep it in Bloop's own folder if you want "resume later".

### P0-2 · One awkward file fails the entire batch **[ran]**

I sent 8 photos to a folder that already held a different `IMG_0001.jpg`. **None of the 8 arrived**, and three empty `.part` files were left behind.

- **Why:** the first error ends the receive loop and drops the other files (`wire.rs:311-334`). A name clash counts as an error (`wire.rs:446-450`).
- **The same problem when sending:** the whole selection is refused if a folder contains one symlink (`files.rs:139-142`), if two files from different folders share a name, or if anything ends in `.part` (`files.rs:69-72`). Most code projects contain symlinks.
- **Fix:** save clashes as `IMG_0001 (2).jpg`. Give each file its own result and its own Retry. Skip unsupported items and say so: "Sent 41, skipped 1 link".

### P0-3 · Failures are silent, and the reason is lost **[ran] [code]**

- The background notifier handles only "Request" and "Complete"; failures are dropped (`src-tauri/src/main.rs:111-115`). With the window closed, a failed transfer says nothing.
- The sender is never told why. In the photo test the receiver knew the reason; the sender saw `unexpected end of file`.
- When a connection stalls, speed and time left freeze at their last values, because they update only when bytes move (`lib.rs:135-153`).
- **Fix:** notify on failure. Send the reason across. Show "Stalled, reconnecting…" after about three seconds without progress.

### P0-4 · Files can arrive without anyone being told **[code]**

- **Trusted sender:** there is no notice at the start. Afterwards a notification reads "Transfer verified" with a file name and no sender (`main.rs:111-120`).
- **Phone uploads:** written straight to Downloads with no notification, no approval and no entry in the app (`crates/web-bridge/src/lib.rs:343-396`). Anyone with the link can do this for up to 12 hours.
- **Fix:** every arrival gets a named notice and a history entry, whatever its trust level. This is the core of your "intrusive" complaint.

### P0-5 · Received files skip the system's malware check **[ran on macOS] [code for Windows]**

A script received through Bloop carried no quarantine mark. On macOS that mark is what tells [Gatekeeper to check a file](https://redcanary.com/threat-detection-report/techniques/gatekeeper-bypass/); Windows uses the [Mark of the Web](https://en.wikipedia.org/wiki/Mark_of_the_Web). Neither appears anywhere in the source.

- **Fix:** apply the mark on both systems, for trusted senders too.

---

## P1: Clarity and friction

> **Status, 24 December 2026:** all done except 14, which needs an Apple Developer membership. For item 5, files are still read before sending, now on all processor cores and with progress and cancel. Hashing while sending would break transfers with 0.4.x. The table describes v0.4.2.

| # | Finding | Evidence | Fix |
|---|---|---|---|
| 1 | **You can't tell who is asking or what they're sending.** The card shows a hex ID even for a saved, named device, plus only the first file's name. `invoice.pdf.exe` looks like any other file. | `ui/main.tsx:576-593`, `wire.rs:33` [screen] | Show the name, a file list with sizes, and a warning on programs |
| 2 | **Any device on the network can flood you.** One unknown device produced 60 prompts at once. There is no limit and no block, and Bloop announces itself to the whole network. | `wire.rs:217-243` [ran] | One pending request per stranger, a Block button, a "Visible to: paired only / everyone" choice |
| 3 | **History is lost on quit**, has no sender or date, and is ordered by internal ID. | `lib.rs:166,174`, `main.tsx:895-963` [code] | A small saved log |
| 4 | **Failed transfers have no Retry button**, though the text says to retry. | `main.tsx:885-890, 922-960` [screen] | Add Retry |
| 5 | **"Preparing files…" has no progress or cancel**, and disables sending. Bloop reads everything before sending: 2.3 s for 1.6 GB here, so about a minute for 40 GB. | `main.tsx:213-230`, `files.rs:124-190` [ran] | Show progress now; hash while sending later |
| 6 | **No free-space check.** A large file fails partway through. | no such call in source [code] | Check before accepting |
| 7 | **Quitting stops active transfers without asking**, and nothing keeps the computer awake during one. | `main.rs:854-884` [code] | Ask first; hold a wake lock while transferring |
| 8 | **A damaged settings file prevents launch**, with no visible message on Windows. | `main.rs:582` [code] | Start with defaults, keep the bad file |
| 9 | **Unfriendly device names.** Bloop uses the network hostname. On campus Wi-Fi this Mac would appear as `vl965-…wireless.example.edu` until renamed. | `lib.rs:37-45` [ran] | Use the computer's own name |
| 10 | **The Devices window is crowded**: 19 controls for two devices, twice the window's height. | `main.tsx:1163-1325` [screen] | See [What to remove](#what-to-remove) |
| 11 | **Internal language on the main screen:** "Relay ready", "Safety ID", "Ticket", "Direct only", "4847 s left", "1 files". | `main.tsx:517-548, 584, 833` [screen] | "Ready", "About 1 h 20 min", "1 file" |
| 12 | **Every error ends with the same advice** to check your files and connection, even for a mistyped code. Raw errors are shown as is. | `main.tsx:468-480` [code] | A plain sentence and one action per error |
| 13 | **Folders can't go to a phone**, and this only appears after the warning screen. | `web-bridge/src/lib.rs:91-95` [code] | Zip folders automatically |
| 14 | **The Mac app isn't notarized.** Friends must go to [System Settings and click Open Anyway](https://support.apple.com/en-us/102445). For a tool you ask friends to install, this may be the largest barrier of all. | `tauri.conf.json` `signingIdentity: "-"` [ran] | Apple Developer ID; the same membership covers an iPhone app |

## P2: Polish

> **Status, 24 December 2026:** done, except automated Mac checks: GitHub's Mac machines repeatedly failed to start for this repository. The program mark is kept only for files from your own devices. Saved clipboard files are removed after 30 days.

- Received files lose their original date and executable permission. **[ran]**
- Copied text and screenshots stay in Bloop's data folder forever (`main.rs:135-155`). **[code]**
- Light mode starts dark before switching. There is no "follow system" option. **[screen]**
- The staged list shows no sizes, and gives folders a file icon (`main.tsx:604-617`). **[screen]**
- `main.tsx:785-787, 791-792, 877-890` can never run: finished transfers are filtered out earlier. **[code]**
- Automated checks run only on Windows, so Mac builds rely on local testing. **[code]**

---

## The five engineering rules

| Rule | Verdict |
|---|---|
| Resumable chunks | **Pass.** 1 MB chunks with saved checkpoints that are re-checked on resume; tested across restarts |
| Safe retries with backoff | **Mostly.** Retries are safe and back off to 12 s, but some permanent errors were retried up to three times first |
| End-to-end integrity | **Pass.** BLAKE3 on each chunk and on the whole file |
| Atomic delivery | **Pass, untidy.** Never a half-written file under its real name, but `.part` files sit visibly in Downloads |
| Graceful on bad networks | **Partial.** Queues and reconnects well; stalls are invisible and the fallback is very slow |

---

## Recommendations for your open questions

### 1. Consent

AirDrop has already taught people the right model: [your own devices are accepted automatically; everyone else taps Accept](https://support.apple.com/guide/iphone/use-airdrop-to-send-items-iphcd8b9f0af/ios). Replace the Trusted checkbox with one question, asked once when pairing: **"Is this your own device?"**

| | Before | On arrival |
|---|---|---|
| **My device** | Saved automatically | Quiet notice: "From Alex's PC: 3 files" |
| **Friend** (default) | Ask: name, file list, Accept / Decline | Same notice |
| **Friend, "receive while I'm away"** | Held inside Bloop, *not* in Downloads | "Maya sent 12 photos. Keep or delete?" |
| **Stranger** | Ask, one at a time, with Block | Same notice |

The third row solves the case you described: someone you trust can always send, and nothing touches your folders until you look. Give it a size limit.

Save everything to `Downloads/Bloop/` instead of loose in Downloads. That one change removes much of the intrusive feeling.

### 2. Pairing

> **Status, 22 December 2026:** built as described below, with one change. Devices meet through iroh's existing relays instead of the Nostr servers used on `main`, which adds no new service. QR pairing is not built. The `spake2` crate still needs a review.

**Use a short spoken code:** `7-purple-lantern-moss`. One person reads it out, the other types it, and *both* devices are saved.

**Why something so short is safe.** The words are never sent. They feed a password-authenticated exchange (SPAKE2), so an attacker must guess live, against your device, once per code. [Magic Wormhole](https://magic-wormhole.readthedocs.io/en/latest/attacks.html) uses two words: a 1 in 65,536 chance per attempt. **Use three words**, which gives 1 in 16.7 million with your existing list. Expire codes after 10 minutes or three wrong tries.

**Already on `main`:**

| Piece | File on `main` |
|---|---|
| Code generation and forgiving typing | `net/src/pair_code.rs` |
| SPAKE2 exchange, plus the QR version | `net/src/pairing.rs` (250 lines, no network code, so easy to move) |
| Finding each other without a Bloop server | `net/src/nostr.rs`, `nostr_relays.rs` |
| Accept rules, including "ask first" | `web/src/transfer/acceptRule.ts` |

I read these but did not run them on this branch. `main` shares no history with this branch, so copy the files over; don't merge. Have the `spake2` dependency reviewed before calling it "very secure": a comment in `net/Cargo.toml` on `main` marks it as an open question.

**Ways to pair, one screen:** in the same room, scan a QR code. On a call, say the code. By message, send a link. On the same Wi-Fi, click the device and confirm a matching number.

This one idea replaces device codes, safety IDs and tickets.

### 3. History and preview

**Preview**, in order of effort:
1. Show the full file list, sizes and types before accepting. The data is already there; this is UI only.
2. Let people untick files. [LocalSend's protocol](https://github.com/localsend/protocol) supports partial acceptance.
3. Small thumbnails, from paired devices only, so strangers can't feed images to your computer.

**History:** one collapsed line, as now. Opened, it lists by day: who, what, when, with *Show in folder*, *Send again* and *Remove*. Include "Don't keep history". Store it as a small local file.

**I'd leave out** tags, collections and an organizer. Your vision says Bloop is not a cloud drive, and Finder already does this. A saved history plus "Send again" covers preparing, sending and looking back.

### 4. Phone

A web page can't receive when closed, appear in the share sheet, or start a transfer to a sleeping tab. So:

1. **Now:** make phone uploads visible in the app (P0-4). Allow folders.
2. **Next:** a real iPhone and Android app, using the existing Rust engine through [Tauri 2](https://v2.tauri.app/start/) or [iroh's Swift library](https://docs.iroh.computer/languages/swift). Share sheet → Bloop → pick a device. This is the only thing that truly fixes your first note.
3. **Not recommended as the main answer:** a hosted web version. [Browsers can use only relays](https://docs.iroh.computer/deployment/wasm-browser-support), never direct connections, so it inherits the slow path.

**Prove first:** whether iOS lets a long transfer continue in the background. I couldn't confirm this from Apple's documentation. Build a small test before committing.

### 5. Messaging

> **Status, 24 December 2026:** a message can go with any transfer. It shows in the request, the notification and the history. Text sent alone still arrives as a file with a Copy button.

Build **notes**, not chat:
- An optional line with any transfer: "Final cut, use this one."
- Text and links as their own item, shown in Bloop with a Copy button. Today they arrive as `Text-1734….txt` in Downloads.

Full chat brings unread counts, delivery states, moderation and message storage, for something people already have elsewhere. If notes get heavy use, revisit it.

### 6. Speed on any network

> **Status, 24 December 2026:** sending 2,001 small files between two engines on this Mac went from 22 s to 4.3 s. Your own relay is still open: it needs a server.

| Path | Measured on this M1 Pro | Reading |
|---|---|---|
| Direct, large file | Usually 93–135 MB/s; three slow runs at 30–37 | Raw transport managed 140–147, so Bloop adds little overhead. **I did not find the cause of the slow runs.** |
| Direct, 2,000 tiny files | **0.48 MB/s** (93 files/s) | Each file is flushed to disk at least twice and handled separately |
| Public relay only | **0.12 MB/s** | 1 GB would take over two hours |

Both ends ran on one computer, so these are not real-world speeds. The relay figure is a single run from campus Wi-Fi.

1. **Run your own relay.** The public ones are [rate-limited and not meant for production](https://docs.iroh.computer/iroh-services/relays/public). Iroh says [about 9 in 10 connections go direct](https://docs.iroh.computer/about/faq); campus networks are a likely home for the rest. Relayed traffic stays end-to-end encrypted. Two or three regions would cover most people.
   - **Code change needed:** Bloop currently rejects any relay that isn't a default one (`lib.rs:537-541`).
2. **Bundle small files** into shared streams with fewer disk flushes. This should be the largest gain in code.
3. **Raise the send window** for long distances. The 10 MB default limits a 200 ms connection to about 50 MB/s, so it matters only on very fast links.
4. **Leave congestion control alone for now.** Your notes on `main` record the newer option (BBR) running far slower on loopback.

Record the share of real connections that go direct before spending more here.

---

## What to remove

> **Status, 24 December 2026:** tickets moved into Connect a device, and the group filter appears only with more than three devices. Groups and colours stay, under More, because they are in use.

Each of these adds weight without helping a file arrive:

- **Groups, group filter and device colours.** Useful with dozens of devices; you have one.
- **Safety ID in the header and on every device.** Show it only while pairing.
- **The separate Share ticket / Receive ticket buttons**, once codes exist: one "Connect" button.
- **"Direct only" and the diagnostics panel:** move to Settings → Advanced.
- **The permanent "Active transfers: nothing in progress" area.** Show it only when something is happening.

The main screen then has a drop area, your devices, and whatever is moving.

## What Bloop still truly needs

Beyond your list, only these: name-clash handling, a free-space check, staying awake during transfers, a warning before quitting, Block, and notarization. All are above. I would add nothing else.

---

## Order of work

| Step | Contents | Done when |
|---|---|---|
| **1. Trust** | P0-1 to P0-5 | `lifecycle.rs` becomes real tests: 0 of 50 cancels restart, 7 of 8 photos save normally and the eighth is renamed |
| **2. See what's coming** | P1-1 to P1-9; saved history; `Downloads/Bloop/` | You can say who sent what before and after accepting |
| **3. Pairing** | Three-word codes and QR ported from `main`; "My device / Friend" | Two strangers on different networks pair by voice in under 30 seconds |
| **4. Reach** | Own relay, small-file bundling, notarization | A relayed 1 GB file finishes in minutes |
| **5. Phone** | iOS background test, then the app | A photo goes from share sheet to a sleeping-window computer |

**Change the protocol once.** Cancel reasons, sender name, per-file results, partial accept, notes and file dates all alter messages between devices, and old and new versions won't understand each other. Design them together as `bloop/2` during step 1, and keep `bloop/1` working for a release or two.
