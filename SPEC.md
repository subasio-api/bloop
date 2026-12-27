# Bloop 0.6.0 behaviour

What 0.6.0 does. Automated checks cover it, and the device tests passed on Mac, Windows and iPhone (`DEVICE_TESTS.md`). Android has not been tried.

## Desktop workflow
- Two devices connect with a short code (`4821-violet-lantern-moss`). For 0.4.2, use device codes and compare the grouped 16-hex identifier on both screens before saving. Save upserts a route. Forget removes the route, trust and personalization. Only an explicit choice enables auto-accept.
- Settings extend existing JSON with optional local device name and per-key group lists. Serialize mutations, persist before publishing. Search and groups filter recipients without changing send semantics.
- Visible windows participate in Dock/taskbar. Close hides the window; browser sharing stays on until it is stopped. Quit exits. Opening a .bloop UTF-8 ticket stages it for review only.
- Clipboard beam is opt-in, limited to a saved last recipient. Watch automation requires explicit destination and atomic file delivery.
- Native transfer checkpoints are hints. Recheck disk bytes on resume and verify the complete file before publication. Preserve authenticated iroh paths.
- Signed desktop releases download in normal mode. Optional updates install on explicit idle quit only. A required update (newer release line, signature-checked) shows a blocking screen and installs on "Update and restart" once no transfer runs. Preserve application storage. Never display remote release text as HTML.

## Phone app
- Static files on GitHub Pages at `https://subasio-api.github.io/bloop/`, published by `.github/workflows/pages.yml` for `v*` tags or by hand. The build is locked to that address and refuses to run anywhere else. `BLOOP_WEB_ORIGIN` names another address, with or without a folder, for the desktop and the web build alike.
- All links, the worker, the engine and the service worker are relative, so the same files work at `/` and in a folder. The service worker controls and caches only its own folder, and each build has its own cache. No special HTTP headers are needed.
- Stored names start with `bloop`, because a browser shares storage across a whole host. Other pages on that host can read it, so nothing untrusted may be published there.
- The QR code holds the address only. Pairing codes and keys never go in an address.
- The phone speaks `bloop/1`. First contact needs a relay; files then move over a direct WebRTC channel where the network allows it. The phone has no holding area, and nothing arrives while the page is closed.

## Phone without internet
Desktop sharing is explicit and survives minimizing and closing to the tray. Stop, Quit or expiry revokes access. Browser selection is a list of unique staged indices. POST batch returns an opaque job id. GET progress reports preparing, ready, sending, sent or failed. One cached batch per session. A single item keeps its name, multiple items use a stored ZIP with unique flat names. Ranges refer to that same snapshot. Sent means all bytes streamed from the bridge, never proof that iOS saved to Photos. Keep retry and manual reselection available. Upload success requires a committed file on disk.

## Trust, holding and notes
- Wire: never widen an existing struct. An offer is `message, Extra, More`, each postcard-encoded in sequence. v0.4.2 reads the message and ignores the rest; `More` grows only at its end. `More` v1 carries `held_ok`, `expiry_hint` (receiver's limit wins, max 30 days), `note_preview` (140 chars, control characters dropped) and up to 12 previews of at most 32 KB each. Everything in `More` is untrusted and checked; previews are dropped unless the sender is a saved device.
- Selective accept: live transfers request only ticked file indices, which v0.4.2 senders tolerate. Held transfers unpack only ticked files and delete the rest; unticked files never reach the download folder.
- Trust: tiers gate per-person switches. Key changes lock the person's switches until confirmed or rejected. 0.4.2 settings migrate to one-device people without data loss and without remote changes.
- Saving held files is all or nothing: a full disk, an expiry or a second Save never costs them. Dates are kept. Programs stay programs only if the sender is your own device, when they arrive and when they are saved.
- Holding: after the hold timer (default 60 s, Settings 30 s–10 min) a transfer from someone allowed to leave files streams into `Held.noindex`, encrypted per transfer, owner-only, excluded from indexing. Per-person and total caps reject overflow cleanly; expiry defaults to 7 days. The key sits beside the files, so this does not protect against someone who can already read the user's files.
- Relay: the one typed in Settings, or the `BLOOP_RELAYS` built in, is each device's home relay and comes before the public ones. If it does not answer within 8 seconds of starting, or stays away for 45, the device waits on the public relays and goes back once it answers and nothing is moving. Device codes name only public relays, because a reader refuses a whole code over one relay it does not list. 0.4.2 devices, which only use public relays, then reach that device directly or not at all.
- A public relay is shown as "Relay (slower)". With 50 MB or more left to move, Bloop suggests the same Wi-Fi or a hotspot.

## Optional modules (0.7.0, in progress)
- `crates/transfer-core/src/modules.rs` lists them: `message`, `interact`, `reach`. All start off. Only `message` is finished, so Settings offers only that, and a settings file that names another turns nothing on.
- `Module::built` says a module is whole: engine, tested screen and all. Until then it offers no protocol and Settings does not list it.
- A module's switch comes before what a person is allowed (`Node::may`).
- Off costs nothing: no protocol, task, thread, file or element beyond those of 0.6.0, and `settings.json` does not mention modules. `npm run test:footprint` compares the engine with v0.6.0 on the same computer (add `-- --app` for the Mac app), and `web/e2e/zero-footprint.spec.ts` compares the window.
- Turning a module on or off restarts the network, so it waits until no files are moving and no request is waiting.

## Message: `bloop/msg/1` (0.7.0)
- For trusted friends. Both the switch and the person's permission are checked for every message, on both sides. While Bloop is starting and has not loaded its people yet, a device waits for its answer instead of being refused.
- A stream carries one framed `Ask` (`Keys`; `Take` with an id and the sealed bytes; `Holds`, `Hold` and `Carry`, below; `Typing`; `Read` with up to 256 ids) and its `Answer` (`Refused`, `Keys`, `Kept`, `Unreadable`, `Held`). Frames are at most 64 KiB, text at most 4,000 characters. New variants and fields go at the end only.
- Sealing is Olm (3DH and Double Ratchet, `vodozemac`). Keys are asked for over the authenticated connection, so the first message to a device needs both on at the same time. Nothing is held by a server.
- A message is sealed once, in the same transaction that saves the ratchet, and the same bytes are sent until answered `Kept`, which is said only once it is on disk. The receiver knows a repeat by its id. `Unreadable` means a new line and a new seal under the same id.
- It waits up to 30 days per device, at most 500 per device, then shows as expired. A device is tried when it shows itself, otherwise every 30 seconds slowing to 10 minutes. One that turns out to have arrived after all changes from expired to delivered.
- When another device now has a friend's old address and answers there, each known network address is called by itself, so a wrong answer at one does not end the call at the right one.
- Another of your own computers can hold messages while this one is off. It is off until turned on there, in Settings, which shows the switch only to someone with another computer of their own. It keeps the sealed bytes, which it cannot open, at most 500 for each device and no longer than the message would wait, and deletes them once delivered. The message still shows as waiting until the author hears that it arrived. The friend takes one only from a computer saved as the same person as its author, and only on a line the author already opened.
- A device without messages gets text of up to 500 characters as a `bloop/note/1` note, never if it was already sent as a message. A note has no id, so one without an answer is shown as unsure and not sent again.
- `messages.db` is SQLCipher with full-text search. Its key is `message.key`, readable by this user only, or on Windows an entry in Credential Manager. That protects a copied database, not against someone who can read this user's files. Without its key the database is left as it is and Message stays off.
- Files in a message are an ordinary transfer: same offer, consent, resume, hashes and holding. The message only names it, with a file name, count, size and one preview of up to 32 KB (JPEG and PNG sources up to 40 MB). They go to one device of the friend, a reachable one if there is one. The offer is started before the message is written, so a message never names a transfer that does not exist. A device without messages gets the ordinary offer with the text as its note.
- Telling a friend that you are writing, or have read, is chosen per person, off by default, and one-sided: it changes only what you tell them. The core checks the choice again when it sends. "Writing" goes only to reachable devices, at most every 3 seconds, and is never stored. "Read" waits for the author as messages do, up to 30 days.
- The window: a Message button beside each device of a friend who may write, one thread per person as a dialog, search within that person's messages. It says "Delivered" only once a device confirmed it, otherwise what it waits for and when that ends. A message counts as read when the newest one is in view in a focused window. While Message is off, the snapshot has no `messages` and the window neither asks nor listens for any.

## Transfers: `bloop/2`, with `bloop/1` for 0.4.2
- Computers offer `bloop/2` and `bloop/1`; `bloop/2` is used when both have it. `bloop/1` is unchanged for 0.4.2.
- The file list is sent without hashing anything. A file's hash in it stands for name, size and date only. A sender talking to `bloop/1` reads and hashes every file first and redials.
- Offer, acceptance and confirmation are as in `bloop/1`. Each request is a stream: file index (u32) and start offset (u64), plus a fingerprint of the pieces already there when the offset is above 0 (BLAKE3 of their digests in order). The sender answers whether it agrees; if not, both start at 0.
- Data is framed per 1 MiB piece: length (u32), digest, bytes (zstd when shorter). The digest is the piece's BLAKE3 subtree chaining value, or the plain hash for a one-piece file, so the pieces combine into the ordinary file hash. A zero length ends the file, followed by a status (`ok`, `changed`, `unreadable`) and the whole hash. Only an `ok` file whose hash matches is published.
- Files up to 256 KiB with nothing here yet are asked for together: index `u32::MAX-1`, a count, then the indices. A bundle holds at most 64 files and 4 MiB; the sender refuses a request above that. Each entry carries its own status and hash, so one bad file fails alone.
- Held transfers record the hashes as files arrive and write them into the stored list when sealed.
- Congestion control is Cubic. BBR3 can be tried without a new build: set `BLOOP_CC=bbr3`, or put `bbr3` in a file named `congestion` in the data folder. It is far faster on lossy links, slower on clean fast ones, and can stall at high loss, so it is not the default. The phone app always uses Cubic.
- The desktop window is told about moving transfers about 13 times a second, and not at all while nothing changes. These updates carry only numbers and the route; a change of state makes the window ask for a full snapshot. Answers are numbered so an older one never takes progress back.
- Bloop remembers the last 100 transfers that ended. Older ones are forgotten, so it does not grow while it runs.
