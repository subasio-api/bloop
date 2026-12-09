# Bloop run 4 progress

## Done
- Runs 1–3 (branch `overnight-3`): A1–A14. A15 (updates) is written but unverified.
- P1: `npm run e2e:human` (real Edge and Brave). Cause of the failures: everything, including "Allow?", needed the direct link, and the relay never started without it.
- P2: connects over the encrypted relay first, then moves to direct and back; waiting screen and Allow banner; host and approval survive reloads.
- P3: Safari storage fallbacks and Settings > Connection test > "Run a full self-test".
- P4: `npm run bench`, encryption in a worker, 256 KB chunks, 4 files at once, 2 GB verified.
- P5: Ctrl+C stops everything; `npm run stop`, `check:dev`, `clean:temp`; specs remove their temp folders.
- Prep: `CLAUDE.md`, `test:quick`, `test:full`. First full run 2026-12-07: 10 of 12 stages passed (see Known issues).
- Full P1–P4 notes (root causes, evidence, speed tables): `git show 2ad748e:PROGRESS.md`.
- Q1–Q17, lean modular foundation (2026-12-07 and 08): `mesh.ts` (1842 → 299 lines), `Peer`, `People`, `Room`, `store`, games, settings and decor split into focused modules; browser and desktop checks moved to `platform/`; dead code removed (`npx knip` reports nothing); optional parts lazy-loaded (`motion` goes through `ui/lazyAnimated.tsx`, optional UI through `ui/Optional.tsx`); fixed "stays at 1 connected" (a lazy module failing to load unmounted the app); `budget` times the first screen; `e2e/long-session.spec.ts` checks memory; `docs/architecture.md` has the module map and every dependency. Full notes: `git show c608d99:PROGRESS.md`.
- Q18 Q check (2026-12-08): all 12 `test:full` stages passed on `c608d99`, no reruns (webkit skips the 90 that need WebRTC). `budget`: initial JS 81.5 kB (was 119.5), room chunk 89.9 (was 89.0), CSS 10.9, first screen 394 ms first visit and 81 ms returning. `bench`: direct 23.3 MB/s, relay 20.9 MB/s.

- 19 C1 `net/` crate (2026-12-08): iroh 1.6 without default features on aws-lc-rs, rustls `prefer-post-quantum`, X25519MLKEM768 first (classical kept after it for relay HTTPS); no ring in the tree. `net/tests/loopback.rs`: two endpoints echo over 127.0.0.1 with no relay or lookup; `--nocapture` log: `key exchange: client Some(X25519MLKEM768), server Some(X25519MLKEM768)`; a classical-only client is reported as X25519, so the check reads the real handshake. `cargo test` is in `test:full -- base` (passed, 48 s) and CI. clippy and rustfmt aren't installed on this PC, so neither ran.

- 20 C1 IPv6, port mapper, desktop link (2026-12-08): iroh feature `portmapper` on (still no iroh ring); IPv6 was already iroh's default, now tested (`[::1]` echo, and the builder binds both families); tests turn the port mapper off. The app links `net/` and installs its post-quantum TLS provider first thing, so the updater uses it too. Fixed a build broken since A15 (`serde_json` missing). `cargo test` (6) and the desktop build passed; the built app was not launched (see NEEDS HUMAN). Installer: **NSIS 4.09 MiB, MSI 5.33 MiB** (12-06 build: 2.54 and 3.44). Nothing opens an endpoint yet, so most of iroh is stripped; a throwaway build that did gave **5.30 and 7.02 MiB** (budget 12 MB).

- 21 C2 no n0 DNS (2026-12-08): `builder` starts from `presets::Minimal`, swaps in the post-quantum provider, clears address lookups and always takes the relay mode from the caller. `net/tests/lookup.rs` sends all of iroh's HTTP through a local proxy that writes down every request and answers none: the endpoint has no lookup service, dials only its relay (`CONNECT relay.bloop.test:443` plus the relay's `generate_204` probe), dialling an unknown id fails at once, and in 5 s nothing goes to `dns.iroh.link`; a control endpoint with n0's publisher added is caught asking for `dns.iroh.link`. `cargo test` (9) passed.

- 22 C3 identity and endpoint keys (2026-12-08): `net/` keeps an Ed25519 identity key (iroh's `SecretKey`, no new crypto crate) in the OS key store through `keyring-core` (Windows Credential Manager, macOS Keychain, Linux Secret Service), with key files as the fallback when the store can't be reached, refuses a write or hands back something else; a key in the fallback moves into the OS store once it works. An unreadable identity is reported, never replaced. The endpoint key is separate and replaced after 24 h (or when the clock is set back over 5 min). `net/tests/identity.rs` (12) covers create, reload, fallback, migration, a cut-short move, conflicts, replacement, an endpoint running under the key, and a round trip through the real Windows Credential Manager. `cargo test` (21) and the desktop `cargo check` passed. The Linux and macOS store code wasn't compiled here (no targets on this PC); CI (Ubuntu) builds it and skips the real-store test when no Secret Service runs. iOS and Android use the file fallback until their stores come with the phone apps.

- 23 C3 pairing (2026-12-08): `net/src/pairing.rs` (sans-IO, so it runs over any relay) and `pair_code.rs`. Short code `7-purple-lantern`: the number picks the relay topic, the two words (from `shared/src/words.ts`, so app and Rust share them) are the symmetric SPAKE2 password with the `spake2` crate from `pake/`. QR: `BLOOP1` + base32 of the identity key and a one-time secret (109 characters, QR alphanumeric mode). Both then send their identity key and a signature over the session, sealed with AES-256-GCM (random nonce) under a per-direction HKDF key; the pair secret is HKDF of the session key and both identity keys. `net/tests/pairing.rs` (7): two in-process devices pair through a mock relay by code and by QR with matching 256-bit secrets; a wrong code fails on both sides (`WrongCode`); reflected, tampered, forged-QR (`WrongDevice`) and outsider messages are refused; the relay never carries the words, either identity key, the secret or the QR text. `cargo test` (31) and the desktop `cargo check` passed.

- 24 C3 safety number and connection proof (2026-12-08): `net/src/safety.rs` makes the 6-digit number from both identity keys in either order (5,200 rounds of SHA-512, as Signal does; shown as `298 517`), the same for a pair every time; a known answer is pinned and was checked against a separate Node `crypto` version. `net/src/auth.rs` (sans-IO plus `authenticate` over one iroh stream): each side sends a random 32-byte challenge and signs the other's with its identity key, over HKDF(pair secret, TLS exporter bytes of this connection, both challenges) and its role; a failure closes the connection. `net/tests/safety.rs` (3): numbers match after pairing, differ with a man in the middle. `net/tests/auth.rs` (9): contacts pass over a real loopback connection; a wrong key, the wrong pair secret, another connection's binding, a replayed old proof, a reflected challenge and a short message are refused; an impostor is refused and disconnected; a man in the middle passing every byte between two real connections is refused by both. `cargo test` (43) and the desktop `cargo check` passed.

- 25 C3 pairing screen (2026-12-08): "Add a person" on Home opens a lazy `/pair` screen (7.6 kB gz): show a code, enter one, scan a QR code or paste its text, then both screens show the safety number; "Numbers match, save" keeps the contact (key, name, pair secret, checked) in its own IndexedDB, listed under "Your people"; "They're different" saves nothing. `web/src/lib/pairing/` ports `pairing.rs`, `pair_code.rs` and `safety.rs` (SPAKE2 through the `pake/` wasm, the same crate). Fixtures both ways (`net/tests/interop.rs`, `web/src/lib/pairing/interop.test.ts`; delete a fixture to rewrite it): each side pairs with the other's QR payload and sealed identities, and the topics and safety number match. After pairing each side sends its name sealed under the pair secret (an app message; the Rust side needs it once the desktop app pairs). The mailbox is a Worker room `pair-<topic hex>`: the shower lets the first device in and locks the room. A second tab is refused. Unit tests (17) cover code and QR pairing, a wrong code on both sides, a forged QR code, tampering, a number already in use and that the mailbox carries no words, names, keys or secret. `e2e/pair.spec.ts` (3): pair by code, the same number on both, the contact survives a reload, nothing readable reaches the server; a wrong code fails on both; pair by pasted QR text; second tab blocked. It passed 3× in chromium, firefox and webkit; fixed a race found there (the "other side left" notice jumped ahead of its last message, so a wrong code read "left"). `test:quick` passed (2 timing failures passed on their rerun), `cargo test` (46), `budget`: initial JS 81.9 kB, room chunk 78.2 (shared code now sits in chunks the room and pairing share), CSS 11.1, first screen 397 ms.

- 26 C4 rendezvous record (2026-12-08): `net/src/rendezvous.rs` gives each UTC day and each direction a `Slot`: HKDF-SHA256 of the pair secret (info: day, sender and receiver identity keys) makes an Ed25519 key pair (where the record is published and looked up, and what signs it) and an AES-256-GCM key (random nonce; the day and slot key are bound in as associated data). `net/src/record.rs`: endpoint id, publish time, relays, direct addresses, onion address, padded so every sealed record is **888 bytes** whatever it holds (so its length can't tell a Trusted record from an onion-only one); too much to fit is refused, never cut. `net/tests/rendezvous.rs` (5): both sides derive the same slot each way (and the two directions differ); 180 slots over 30 days, two pairings of the same pair and a second contact are all different and none is an identity key; a sealed record holds no key, address, relay or onion text, and two seals differ; another contact's secret, a zero secret, the wrong day, the wrong direction, any flipped bit or a cut-short record are refused; onion-only, small and full (16 addresses) records are all 888 bytes, 60 addresses or 256 relays are refused; UTC day numbers. Two unit tests in `record.rs` refuse malformed plain bytes. `cargo test` (53) and the desktop `cargo check` passed.

- 27 C4 Mainline DHT (2026-12-08): `net/src/dht_lookup.rs`, an iroh `AddressLookup` on the `mainline` crate (no pkarr: the sealed record is the BEP 44 value; no ring added). When iroh publishes, the device's record goes into every contact's slot for today, signed by the slot key with the publish time as sequence number, and again every 30 minutes; adding a contact publishes to it at once (found by the test: iroh had published before the contact was added). `find(contact)` reads today's, yesterday's and tomorrow's slots and keeps the newest record that opens; iroh's `resolve` answers only for endpoint ids learned that way, from the record and then a fresh read. Too many addresses: the last ones are dropped. `net/tests/dht.rs` (2), on a 10-node local DHT on 127.0.0.1: Bob finds Alice by identity alone and connects to her endpoint id with no address (iroh asked the lookup) and an echo passes; Eve with a guessed secret (also posing as Bob) finds nothing, can't open the item in the real slot, and the item holds no identity key, endpoint id, address or secret, under a key that is neither device's. Passed 3 runs in a row (12 s each). `cargo test` (55) and the desktop `cargo check` passed. Records still carry direct addresses for every contact; item 28 limits them to Trusted. Nothing in the app starts a lookup yet.

- 28 C4 records follow trust (2026-12-08): `Trust` (`Untrusted` by default, `Trusted`) in `net/src/record.rs`; `Record::for_contact` gives a Trusted contact the endpoint id, relays and addresses and an Untrusted one only the onion address and the time. The endpoint id is now optional and left out for Untrusted too (with it, anyone could try n0's few public relays and be shown the IP while hole punching), and no relay URL either (a home relay's URL is a home address). `DhtLookup` takes each contact's trust (`add_contact(key, secret, trust)`, `set_trust`, `trust`) and the onion address (`set_onion`); a trust change republishes at once, and each set of records gets a later publish time (the DHT sequence number) than the last, taken together with the contact snapshot, so a record made after removing trust always replaces the Trusted one, even within the same second. `net/tests/dht.rs` `records_follow_trust`: Alice's Untrusted contact Bob gets only her onion address and can't dial her endpoint id; Trusted Carol gets everything; neither DHT item shows her address (raw bytes, either port order, or text), the onion name or her endpoint id; trusting Bob gives him her addresses and taking it back makes the next record onion-only. Unit tests: contacts start Untrusted, what each level gets, an Untrusted record's plain bytes hold no address, relay or endpoint id, two endpoint ids refused. DHT tests passed 3 runs in a row; `cargo test` (59) and the desktop `cargo check` passed. A removed contact's last record stays on the DHT until it expires (a few hours); it holds only what that contact could already see.

- 29 C5 Nostr rendezvous (2026-12-08): the DHT-only lookup became `RendezvousLookup` (`net/src/lookup.rs`) over a list of `Board`s (`board.rs`): it publishes each record to every board and reads all of them at once (each limited to 20 s, so a blocked one never holds up the rest), keeping the newest record that opens. `nostr.rs`: each slot's sealed record as a NIP-01 event of kind 30078 (addressable, so a relay keeps only the newest), signed with BIP-340 Schnorr (`k256`) by a secp256k1 key the slot derives from the pair secret (new each day and direction, not the DHT key), base64 content, a NIP-40 `expiration` 2 h out (republished every 30 min); events read back are checked for id, signature, kind and expiry. `nostr_relays.rs`: WebSocket client (`tokio-websockets`, already in the tree for iroh's relays) over the post-quantum TLS provider, all relays at once with a 10 s limit each, `wss://` only (`ws://` just for loopback); default list of five free public relays (`PUBLIC_RELAYS`; not tried from here, as tests stay offline). `net/tests/nostr.rs` (2) with a local NIP-01 relay that checks ids and signatures with its own code and logs everything it gets: with UDP blocked (the DHT's only node is a socket that never answers) and a dead relay first in the list, Bob finds Alice's record and iroh's `resolve` returns her address, and nothing that reached the relay (even inside the base64) holds an address, either identity or endpoint key, the relay name or the secret; an outsider with the wrong secret, or the right secret but the wrong identity, finds nothing. Unit tests (5): event round trip and NIP-01 id written by hand, authors per slot, forged, altered, expired and never-expiring events refused, `wss`-only addresses. New crates: `k256` with its RustCrypto curve crates and `serde_json` (nothing in the app calls this yet, so the installer is unchanged). `cargo test` (66) and the desktop `cargo check` passed; no ring in the tree.

- 30 C5 local network (2026-12-08): `net/src/local.rs` wraps `iroh-mdns-address-lookup` 0.6, which announces in the clear (endpoint id, addresses, relay, user data, and never takes a TXT attribute back). So a device with no Trusted contact announces nothing: it only listens, under a throwaway id. With Trusted contacts it announces its endpoint id, only private, link-local and loopback addresses (no public address, no relay), and one 8-byte tag per Trusted contact (HKDF of the pair secret via a new per-slot local key, bound to the day and the endpoint id; at most 16, sorted, so who is left out with more changes daily). A reader takes an announcement as its contact's only if it carries the tag that contact would make for it (today, yesterday or tomorrow). Stopping restarts mDNS instead of editing what was announced. `RendezvousLookup::with_local_network` announces on every contact or trust change and every 30 min, and `find` merges a device heard now with the boards' record (local addresses first; a record for an older endpoint id gives way). Contact secrets and trust moved to `contact_book.rs` (`lookup.rs` back under 300 lines). `net/tests/local.rs` (2), real multicast on this PC, no DHT, Nostr or internet: with every contact Untrusted an outside mDNS listener hears neither device for 6 s and neither finds the other; once Alice trusts Bob he finds her and connects by endpoint id alone (echo), the listener hears her loopback address, no relay and one tag naming nobody, and still nothing from Bob; once Bob trusts her back she finds him; removing trust stops her announcing at once. Second test: Alice trusts Carol, not Bob; Carol finds her, Bob (hearing the same announcement) doesn't. Passed 3 runs in a row (about 7 s). Unit tests (4): only this network's addresses and the tags go out, 16 tags fit and junk is skipped, tags differ per direction, day, pair and endpoint, merging. No old LAN-mode code existed to remove. `cargo test` (72) and the desktop `cargo check` passed; no ring.

- 31 C6 file layer (2026-12-08): `net/src/chunks.rs` (sans-IO `Sealer` and `Opener`), `file_key.rs`, `file_error.rs`. A random 256-bit transfer key; each file's key is HKDF-SHA256 of it, the file number and the cipher. Chunks are 1 MiB (only the last may be shorter), each frame `kind | suite | random nonce | ciphertext | tag`, sealed with AES-256-GCM when the CPU has AES and carry-less multiply, else XChaCha20-Poly1305; the associated data binds the kind, cipher, file number and place, so a moved, repeated or foreign frame doesn't open. An end frame carries the count, length and a BLAKE3 digest over every chunk's BLAKE3 hash; no end frame means `Truncated`. A refused frame changes nothing, so the right one can still follow. `net/tests/file_layer.rs` (10): round trips for both ciphers at 0, 1, 1000, 1 MiB ±1 and 3 MiB+ bytes; every flipped bit (2 per byte, every frame) refused; reordered chunks, an early end frame, repeated chunks and frames after the end refused; cut short at every point (`Truncated`) or with the end frame moved up; cut-off frames; frames from another file number, transfer key or cipher, unknown kinds and ciphers refused. Unit tests (6) cover what only a holder of the key could forge: a chunk after a short one, empty or oversized chunks, an end frame lying about count, length or digest, a cipher change mid-file, the chunk limit. The previous three runs wrote this but could not compile it (runner permissions); this run fixed the one compile error (a match arm in a test). New crates: `chacha20poly1305` with `chacha20` 0.9 and `poly1305` (`blake3` was already in the tree). `cargo test` (88) and the desktop `cargo check` passed; no ring.

- 32 C6 manifest and resume (2026-12-08): `net/src/manifest.rs` (`ManifestSealer`, `ManifestOpener`) and `manifest_entry.rs`. Every file's and folder's path (folder names, then its name) and size, in a binary listing sealed as its own chunk stream under the transfer key, with a key and associated data no file stream shares (`Stream::Manifest` beside `Stream::File(n)` in `file_key.rs`), so it gets the file layer's checks for free. Padded with zeros to a multiple of 4 KiB, so frame lengths hide name lengths; written and read entry by entry (memory stays at about one chunk for any number of files). Entry `n` is stream `n`. Names that would make a path ambiguous (empty, `.`, `..`, `/`, `\`, NUL, over 1024 bytes, over 64 deep) are refused when added and when read; item 33 still cleans names for the disk. Resume: `Sealer::resume` and `Opener::resume` start at chunk k from the BLAKE3 hashes (`chunk_hash`) of the k full chunks kept (a short last chunk is sent again), with either cipher; the end frame's digest proves both sides agreed on all of them. `Progress` moved to `chunk_progress.rs` (`chunks.rs` under 300 lines). `net/tests/manifest.rs` (6): round trip with both ciphers (Unicode names, empty folder, zero and `u64::MAX` sizes, empty manifest); 20,000 entries streamed through several chunks; no name (UTF-8, UTF-16 or its first 4 bytes) and no size readable in the frames; the same frame lengths for 1 short entry, 6 entries and none; flipped, swapped, repeated, cut-short, wrong-key and file-stream frames refused; ambiguous names refused when added, and nothing of them written. `net/tests/resume.rs` (5): resumed after 0 to 5 of 5 chunks with AES→XChaCha, XChaCha→AES and AES→AES, the bytes and summary equal to an uninterrupted transfer; resumed four times in a row; a kept chunk changed on disk fails the end check; sides starting at different chunks, or another file's place, refused; a manifest of a folder and 3 files with the middle one cut after 3 chunks and resumed on another cipher. Unit tests (5): forbidden entries sealed by hand (unknown type, depth 0 or 65, empty, `.`, `..`, separators, NUL, bad UTF-8, too long, bytes after the end, no end, cut mid-entry) refused; a listing cut at every byte reads the same; a bad entry ends the manifest; padding must be zeros; file and manifest frames never cross. `cargo test` (104) and the desktop `cargo check` passed. No new crates.

- 33 C6 to and from disk (2026-12-08): `FileSource` (`file_source.rs`) reads and seals one 1 MiB chunk at a time, resumes from chunk k (hashing the chunks before it again), and stops with `Changed` if the file's size differs from its listing or it is cut short while sending. `FileSink` (`file_sink.rs`) writes into a hidden `.bloop-<16 hex>.part` next to where the file belongs (random, so the name tells nothing), never past the size in the manifest (`WrongSize`, checked before writing), and only after the end frame checks out syncs it and puts it in place without replacing anything: a hard link that fails if the name exists (atomic on NTFS, APFS, ext4), then `name (1)`, `name (2)`...; on file systems without hard links (FAT, exFAT) the name is checked just before a rename (only another local program could race it, never the sender). `resume` keeps the partial file's full chunks (hashed again from disk, so a changed byte fails the end check) and drops a torn tail; `discard` deletes it. `Placer` (`placement.rs`) gives each top-level folder of a transfer a new folder (`Photos (1)` when `Photos` exists) and refuses any cleaned piece that isn't one plain path component. `clean_name` (`safe_name.rs`), the same on every system: control characters and `<>:"/\|?*` become `_`; bidi overrides and direction marks are removed (`invoice‮fdp.exe`); trailing dots and spaces and leading spaces are trimmed (`..` becomes `_`); Windows device names (`CON`, `nul.txt`, `COM1`, `LPT¹`, `CONIN$`...) get a `_` in front; names are cut to 240 bytes on a character boundary, keeping a short extension, so ` (n)` still fits. `net/tests/disk.rs` (7): disk to disk at 3 MiB+, 1 MiB, 0 and 1 bytes; interrupted after 0, 1, 3 and all 6 chunks (end frame lost), with and without a torn chunk at the end: only the partial file is in the folder, then the resume completes and verifies; a changed frame, and a kept chunk changed on disk before resuming, never get saved, and `discard` leaves the folder empty; an existing `report.pdf` and `Photos/a.jpg` stay untouched while the same names arrive as `report (1).pdf`, `report (2).pdf` and `Photos (1)/…`; 12 hostile raw paths (`..`, `../../etc/passwd`, `/etc/passwd`, `C:\Windows\win.ini`, UNC, `CON`, `nul.txt`, `a:b`, bidi override, trailing dots, empty name, `?`) land at the expected cleaned paths inside the download folder and nothing appears beside it; a sender sending more or fewer bytes than listed is refused; a source that changed, or a resume past its end, is refused. Unit tests (4): 38 hostile names, every cleaned tricky name is one plain component, long-name cutting, numbering. Temp folders are `bloop-net-…` with a drop guard (as in `identity.rs`); the run couldn't list the temp folder to double-check. `cargo test` (115) and the desktop `cargo check` passed. No new crates.

- 34 C6 seal benchmark (2026-12-08): `net/examples/seal_bench.rs` (`cargo run --release --manifest-path net/Cargo.toml --example seal_bench`) seals 1 GiB of 1 MiB chunks on one thread (random nonce, encryption, tag, BLAKE3 chunk hash, new frame), then opens them, for both ciphers. `net/` now builds with the desktop app's release settings (`codegen-units = 1` added) so it measures what ships. At `opt-level = "s"`: **AES-256-GCM seal 304 MB/s, open 292; XChaCha20-Poly1305 seal 429, open 404.** Both `Cargo.toml`s now build `bloop-net` (where the generic cipher code is instantiated), `aes`, `aes-gcm`, `ghash`, `polyval`, `chacha20`, `poly1305`, `chacha20poly1305` and `blake3` at `opt-level = 3`, the rest still at "s": **AES-256-GCM seal 918 MB/s, open 833; XChaCha20-Poly1305 seal 1007, open 884** (two runs, within 2%; this PC picks AES). `cargo test` (115, which also builds the example) and the desktop build passed: NSIS 4.11 MiB, MSI 5.34 (were 4.09 and 5.33; the app doesn't call the file layer yet, so most of it is still stripped).

- 35 C6 files between iroh endpoints (2026-12-08): `send_files` and `receive_files` (`net/src/transfer.rs`): one transfer is one bidirectional QUIC stream the sender opens: a version byte, the random transfer key (only inside the connection, which the caller has authenticated), then every frame as `length (4) | frame`; the receiver answers with how many files it saved once all checked out, and stops the stream on any error. `OutgoingFrames` (`outgoing.rs`) lists every file first (a missing file fails before a stream opens), then gives the sealed manifest and each file's frames in order; `IncomingFiles` (`incoming.rs`) saves them into the download folder through `Placer` and `FileSink`, refuses anything after an error, and deletes the file it was writing on any failure or when dropped (finished files stay). Reading and sealing, and opening and writing, run on blocking threads at most 4 frames ahead of the network; a length over the largest frame is refused before it is read. No size or count limit; the receiver holds only the listing. `net/tests/transfer.rs` counts every heap allocation in the test binary: **1 GiB arrives with the same BLAKE3 hash in 8.0 s (134 MB/s, test build, same in release), heap +12.2 MiB, against +12.0 for 64 MiB**; skipped under 15 GB free after its 2 GiB (free space from `GetDiskFreeSpaceExW`, `df` elsewhere). **10,000 small files (0 to 4 KiB, 20 folders, and an empty folder) in 16.6 s (601 files/s), all hashes match, heap +5.5 MiB.** `net/tests/transfer_errors.rs` (8): stream reset or ended mid-file (only finished files stay, no partial), a flipped bit, the wrong key, another version, an oversized frame, a missing file (nothing reaches the receiver), a receiver that can't save (the sender gets an error), a file changed after listing, frames after the end or after an error; passed 3 runs in a row. Test builds now optimise dependencies and `bloop-net` (`opt-level = 2`, debug assertions on): unoptimised, the gigabyte crawled at 3 to 4 MB/s. `tokio` gains `sync` (in the tree). `cargo test` (125) and the desktop `cargo check` passed. 601 files/s is mostly a disk sync per file; 134 MB/s is for item 36 to raise.

- 36a C6 one transfer over up to 4 connections (2026-12-08): files are cut into 16 MiB parts (`part.rs`, from the size alone, so both sides agree); a part is the file's own chunk frames, numbered by their place in the whole file, with an end frame over its own chunks, so it opens only where it belongs, and a file of one part is sealed exactly as before (`Sealer::part`, `Opener::part`, `FileSource::part`, `PartSink` in `part_sink.rs`; `FileSink` is now built on it). `send_files(&[Connection], ..)` and `receive_files(&[Connection], ..)` (`send.rs`, `receive.rs`, wire format in `transfer.rs`, version 2) run one lane (bidirectional stream) per connection, 1 to 16, the same connection may repeat: each lane's head carries the key, its number and the count (checked to match); lane 0 carries the manifest; then each lane takes the next part from a shared queue (`OutgoingFiles`), so a big file's parts go over every connection at once. `IncomingFiles` (`incoming.rs`) takes parts in any order, each through its own file handle; a part not listed, sent twice or before the manifest is refused (`DiskError::BadPart`); the lane that finishes a file's last part syncs it and puts it in place; any error on any lane stops every lane (a `watch` channel), resets the streams, deletes every unfinished file and reports the first real cause. Frames in flight are shared by the lanes (2 in all, at least 1 per lane), so memory doesn't grow with them. Found on the way: noq 1.6 (newest) closes a connection with "too many gaps in stream buffer" when over 1,024 unread pieces of one stream can't be merged; a full packet then a tiny one per small file, while the receiver was busy syncing, did it every time with 10,000 files over 4 connections (no packet was lost: 2,349 sent, 2,348 received). The sender now gathers small writes to 16 KiB, or sends after 5 ms with nothing new. **`npm run bench:native` (1 GiB, this PC, 4 runs): 4 files: 1 connection 128 to 138 MB/s, 4 streams of 1 connection 142 to 149, 4 connections 173 to 267; one 1 GiB file: 1 connection 112 to 136, 4 connections 196 to 294** (raw QUIC: 1 connection 147 to 156, 4 connections 414 to 419; the runs swing, even disk writes went 648 to 1,099 MB/s). 4 connections kept. Two frames per lane reached 305 and 294 MB/s but peaked at 47.9 MiB of heap against the 48 MiB test limit, so one it is. `net/tests/transfer.rs`: 1 GiB over 1 connection 130 to 136 MB/s, heap +10.3 MiB against +10.1 for 64 MiB; over 4 connections 290 to 295 MB/s, heap +38.6 to +43.4 MiB (limit 48; the size check allows 4 MiB per connection, since each connection's QUIC buffers swing by a few MiB; one connection keeps the 4 MiB bound over 64 parts, so a leak per part would show); 10,000 files over 4 connections 690 to 702 files/s (was 601), heap +11.8 MiB. `transfer_errors.rs` (9, 3 runs in a row): the old cases on the new wire, plus lanes that disagree (count, order, key), a part sent twice, unlisted or under another file's header, and a changed chunk on lane 1 deleting the file lane 0 was writing; `incoming.rs` (3): parts in any order make the file, a part ends once, nothing after an error; `parts.rs` (4): a part resumes on disk from every chunk, a changed kept chunk fails it, resuming outside a part is refused, a part opens only as itself. `cargo test` (135) and the desktop `cargo check` passed. The app opens the connections when it wires this in (items 38, 39).

- 37 Desktop real file paths (2026-12-08): `web/src/platform/nativeFiles.ts` gives the desktop app paths instead of `File` objects: `pickNativeFiles` (system picker, files or folders), `watchNativeDrops` (window drop and hover, from Tauri's drag-drop event; the app already has Tauri's drop on, so the browser-style `File` drop never fires there) and `describePaths` (name, size, folder or not, through `plugin-fs` `stat`; an unreadable path is skipped). All return null in a browser, so browsers are unchanged; nothing in the UI calls them yet (item 38 adds the commands that read the paths in Rust). The Tauri calls sit behind a small `NativeApi` so tests replace them. Capabilities gained `dialog:allow-open` and `fs:allow-stat`; `@tauri-apps/api` is now a declared dependency (already installed through the plugins, listed in `docs/architecture.md`). 10 unit tests (path names with either slash, folder and file sizes, cancel, skipped and repeated paths, hover and drop, empty drop, browser null); `lint`, `knip` (nothing new) and the desktop `cargo check` passed; `test:quick` passed (one known timing failure, `scene.spec.ts` desks never overlap, passed on its rerun).

- 38 Desktop offer, accept and progress commands (2026-12-08): the receiver fetches, so nothing can arrive unasked. `net/`: `Outbox::offer` (`outbox.rs`) lists the picked paths (names and sizes only: `list_paths` in `listing.rs`, folders with everything in them, empty ones too, symbolic links left out so a folder can't lead outside itself) and returns a `Ticket` (`ticket.rs`: the sender's endpoint address, a random 32-byte one-time token, 4 lanes, the totals; one opaque base64url string, to go only through the room's encrypted channel). The sender never dials. The receiver, once its person accepts, dials every lane with `fetch` (`fetch.rs`), each sending `version | token | lane | lanes` on a one-way stream; only when every lane has arrived with the right token does `send_files_metered` start, and the offer is gone (a second fetch gets `TransferError::NoOffer`). A wrong token, a bad or missing request (10 s), or a lane count the offer doesn't have closes the connection without a byte of any file; a lane that leaves before the rest frees its place. `withdraw` takes an offer back. `Meter` (`meter.rs`) counts plain file bytes sent and saved (`send_files_metered`, `receive_files_metered`; the old calls are unchanged). Desktop (`desktop/src-tauri/src/native/`): commands `native_pick` (Rust opens the system picker and remembers what was chosen; files dropped on the window are remembered too), `native_offer` (refuses any path the person didn't pick or drop, before starting anything, so a page in the webview can't send a file nobody chose; returns id, ticket and totals), `native_withdraw`, `native_accept` (ticket → the Downloads folder) and the `native-transfer` event (id, direction, waiting/active/done/failed/withdrawn, bytes done and total, files, error, saved paths), every 250 ms while bytes move and on each change, never while waiting. The endpoint starts on the first offer or accept (loopback-only in tests), with relays off for now (item 42 adds them; trust is enforced in item 52; stopping a running transfer is item 40; the webview doesn't call these yet, item 39). `nativeFiles.ts` picks through `native_pick`, and the webview lost `dialog:allow-open`. Tests: `net/tests/offer.rs` (5): a 20 MiB file and a nested folder with an empty one arrive over 4 lanes from a ticket read back from text, both meters equal the total, a second fetch is refused; the sender's endpoint makes no connection and sends nothing while waiting, a wrong token, a junk request, a wrong lane count and a lane that leaves early change nothing, then the real fetch works; a withdrawn offer can't be fetched; a missing path fails the offer; listing order and totals. Unit (3): ticket and request round trips and damage, meter counts. Desktop `cargo test --lib` (4): two apps on loopback, offer then accept: files match, progress only goes up and ends at the total on both sides, and the JSON of the offer, the id and every event holds none of the file's text; unpicked, inside-a-picked-folder and `..` paths refused before the endpoint starts; nothing moves and the receiver's endpoint doesn't even start before accepting, withdrawn offers fail on accept with "the sender has no such offer any more". `net` `cargo test` (143), `lint`, the `nativeFiles` unit tests and the desktop build passed: NSIS 5.51 MiB, MSI 7.31 (were 4.11 and 5.34: iroh is now linked in; budget 12).

- 39 Desktop iroh path in the send queue (2026-12-08): the app says `iroh: true` in its `hi` (sealed, inside the existing channel; `Peer.iroh`). What is sent is now a `File` or, in the app, a picked path (`transfer/outgoing.ts`, `NativeFile`): the app's Choose files and window drops go through `pickNativeFiles`/`watchNativeDrops` (window drops in the app never fired before, Tauri takes them), folders are left out until item 103. Per attempt, `Sender` asks Rust for an offer only if the file is a path and the peer said `iroh` (`offerIroh`, never throws) and adds its one-time `ticket` to the usual offer; the receiving app, once accepted (ask-first unchanged), fetches it in the background straight into Downloads (`takeViaIroh` in `irohReceive.ts`, not holding up the control chain), sending `prog` and `ok` back as for any file; the inbox shows "In Downloads" and hides Pause and Cancel for it (item 40). Fallback, with nothing shown: Rust's offer fails (sender sends no ticket); or the fetch fails, or nothing moves within 20 s (`receiveIroh`): the receiver accepts the old way answering the latest offer (a re-offer during the fetch only updates it), the sender withdraws the ticket and streams the old way, reading the picked file through `native_read` (async, at most 1 MiB, picked paths only, `read.rs`) and hashing it with `native_hash` (BLAKE3 in Rust, the same hash the webview gives a `File`). Browsers ignore tickets; a `File` never gets one. Platform wrapper: `platform/nativeTransfer.ts`. Tests: `iroh.test.ts` (17): app→app over iroh, never read in the webview, no offers left; app→browser (no ticket, read from disk in pieces); browser→app and browser→browser; a pasted `File` in the app; iroh blocked at the receiver, at the sender, silent, and a damaged ticket all arrive the old way with no error and nothing saved twice; progress, other transfers ignored, a slow transfer not cut off once moving, listener removed; folders filtered, offsets, empty and shrunk files. `receiver.test.ts` (5, the real `Receiver` with storage mocked): app fetches and sends `prog`, `ok`, never `accept`; blocked → `accept` with the second offer's key and no error; ask first; a browser ignores a ticket; an offer without one goes the old way. Desktop `cargo test --lib` (6, `read.rs` 2), `npm test` (275), `lint`, `budget` (room chunk 80.0 kB) and `test:quick` passed (two known timing failures, `chat-files` and `scene` merge, passed on rerun). Not done here: a hand test between two real apps, and the desktop bundle build. Known edge: if iroh connects only after the 20 s fallback started, the file can arrive twice (once in Downloads); item 40's cancel closes it.

## In progress

## Next
C: account-free connectivity (`docs/connectivity.md`; read its Verification notes first). The old path stays until its replacement works.

**Hand test gate before C4: DONE** (iroh-doctor, 2026-12-07). C4 to C14 may start.
- eduroam: UDP v4 yes, IPv6 no, NAT mapping varies by destination (hard NAT), nearest n0 relay use1 ~23 ms.
- Phone hotspot (mobile data): UDP v4 yes, IPv6 no, easy NAT, use1 ~49 ms.
- Home Wi-Fi: not tested yet.
- Expected: eduroam to an easy-NAT network hole punches directly (iroh 1.0, hard + easy); eduroam to eduroam needs relay or Tor; same campus uses Nearby. No design change.
- One campus only: no path or fallback is removed, simplified or moved down because of this.

36. [hard] [blocked] C6: `npm run bench:native`, file to file with both encryption layers; try 1 and 4 streams and keep parallel only if it helps.
   Done when: at least 500 MB/s is recorded, or the numbers show the disk is the limit.
40. [hard] Desktop: pause, resume (from verified chunks) and cancel on the new path.
   Done when: tests cover all three and cancel leaves no partial file.
41. [hard] C7: path racer as pure logic: start every path, keep the best, move up or down mid-transfer.
   Done when: a simulated transfer moves from relay to direct without restarting, and one cut halfway still verifies.
42. [hard] C7: n0 public relay first, then hole punch over IPv6 and IPv4; hook to start Tor after a few seconds without a direct path.
   Done when: against a local test relay, a connection starts relayed and becomes direct; with UDP disabled, a file completes over the relay with no user action.
43. C7: show Nearby, Direct, Relay, Tor or Slow route; remove the "Direct only" setting (users choose only Trust and Private mode).
   Done when: `test:quick` passes with every label covered.
44. C7: Trust button on each contact, a suggestion after repeated exchanges (never automatic), and the Private mode switch. Not enforced yet.
   Done when: tests cover the suggestion, and removing trust is saved at once.
45. [hard] Desktop: the new path keeps accept rules, receiving from the tray, save location and queued sends that exist by now.
   Done when: each existing one has a test on the new path.
46. [hard] C8: spike: how the iroh relay client trusts a home relay (Let's Encrypt IP certificate or one pinned at pairing; browsers cannot pin).
   Done when: a short finding is in this file, saying what browsers can use.
47. [hard] C9: embed `iroh-relay` in the desktop app, off by default, port-mapped, using the C8 finding.
   Done when: it starts and stops cleanly in tests and the desktop build succeeds.
48. [hard] C9: the home relay serves only the owner's contacts, and joins the racer before n0.
   Done when: two endpoints with UDP disabled send a file through it on loopback with the racer picking it by itself, and a stranger is refused.
49. [hard] C10: `arti-client` onion service with restricted discovery (an experimental feature, see Verification notes).
   Done when: an in-app test connects to its own onion service and sends 10 MB.
50. [hard] C10: Tor as a path: last fallback, and Private mode for discovery as well as data (no DHT).
   Done when: tests show Private mode starts no direct, relay or UDP path; with UDP disabled and relays unreachable, a file completes over Tor by itself.
51. [hard] C10: bridges: ship the helper programs on desktop, switch to WebTunnel then Snowflake when plain Tor is blocked, and "Always hide Tor use".
   Done when: with plain Tor blocked in a test it switches by itself and a file arrives and verifies; installer size is in the Done line.
52. [hard] C10: enforce trust in the desktop app: Untrusted contacts get only Tor and Nearby. Browser peers wait for the owner's answer under NEEDS HUMAN.
   Done when: tests show no direct or relay attempt and no IP address sent to an Untrusted contact.
53. C11: Windows Wi-Fi Direct legacy access point that starts and stops from the app.
   Done when: it starts and stops cleanly; the cross-device run is a hand test.
54. [hard] C11: Nearby screen: QR join code (network name, password, one-time secret), connect over that link, reconnect to the old network after.
   Done when: tests cover the QR payload and the restore step; with internet, relays, DHT and Nostr blocked, a file completes over the local link (simulated on loopback).
55. C12: Tauri Android project that builds with `net/` inside. If the Android SDK is missing, record it under NEEDS HUMAN.
   Done when: a debug APK builds, or the missing tool is recorded.
56. C12: Android Wi-Fi Aware plugin (Kotlin).
   Done when: it builds and its unit tests pass.
57. C12: Android local-only hotspot fallback.
   Done when: it builds and its unit tests pass.
58. C12: iOS Wi-Fi Aware plugin (Swift). Building it needs a Mac: write it and record that under NEEDS HUMAN.
   Done when: the plugin and its tests are written and the Mac step is recorded.
59. [hard] C13: Capsule: export a transfer as one encrypted `.beam` file for a paired contact, and import it.
   Done when: a round trip works and any other key fails; with every live path blocked, the app offers a Capsule by itself and the imported file verifies.
60. C14: connection test in Rust: UDP, IPv6, NAT type, relay and Tor reachability.
   Done when: it runs on loopback and results are stored only on the device.
61. C14: diagnostics screen with a shareable text report, joined with the existing self-test.
   Done when: the report is produced in a test and holds no readable IP address.
61a. [hard] C check: hostile networks, one test each, through the path racer with no route setting: UDP fully blocked; only the TCP relay port (standing for 443) open; UDP, relays and plain Tor blocked (bridges); no internet (Nearby); no live path at all (Capsule).
   Done when: each test blocks those paths itself, the transfer completes and verifies, and `test:full -- base` runs them.

W: leave Cloudflare, one step at a time (every step keeps `test:quick` passing and the app connecting)

62. W: put signaling behind one interface in `transport/`, with the Worker as its first implementation.
   Done when: no other module imports `partysocket` and `test:quick` passes.
63. [hard] W: our own signaling over public Nostr relays (Trystero-style; PAKE still before SDP; topics hashed from the room code).
   Done when: two pages connect through a local test relay and a capture shows only ciphertext.
64. [hard] W: the same over BitTorrent WebSocket trackers.
   Done when: two pages connect through a local test tracker.
65. [hard] W: move what the Worker enforced into the host: code-guess limit, room lock, room size, seat kept across reloads.
   Done when: the cases in `admit.test.ts` and `lock.test.ts` pass against the host logic.
66. [hard] W: run Worker, Nostr and trackers together and use whichever connects; the CSP lists the exact public hosts.
   Done when: `test:quick` passes with the Worker running and with it stopped.
67. W: replace `stun.cloudflare.com` and `/ice` with a fixed list of account-free public STUN servers.
   Done when: a search for `stun.cloudflare` finds nothing in `web/` and `test:quick` passes.
68. [hard] W: the C6 file layer in the browser (the same Rust compiled to WebAssembly, lazy-loaded). Needs C6.
   Done when: shared test vectors pass in both and `budget` passes.
69. W: spike: iroh in WebAssembly (relay only), its size and load time. Needs C1.
   Done when: a page and a native endpoint exchange bytes through a local relay and the size is recorded.
70. [hard] W: browser and app use the iroh relay over WebSockets when WebRTC fails (home relay if present, else n0), alongside the old relay.
   Done when: with WebRTC blocked and the Worker stopped, a file arrives and verifies.
71. W: self-test without the server echo partner.
   Done when: it passes with the Worker stopped.
72. W: spike: desktop answering browsers from Rust (`iroh-webrtc-transport` is alpha, or a plain WebRTC crate). Until it works, the webview keeps answering.
   Done when: a short finding is in this file.
73. W: `dev`, Playwright and the human suite use a local Nostr relay and local iroh relay instead of `wrangler`.
   Done when: `test:quick` and `test:full -- human` pass without starting the Worker.
74. W: delete the Worker: `signal/`, the Durable Object relay, TURN and `/ice` code, `partysocket`, `wrangler`. Only when every W item above is Done.
   Done when: `test:quick` and `human` pass, and two browsers connect once through the real public relays with nothing local but the web app.
75. W: build the browser client as one self-contained HTML file with its CSP inside (replaces Cloudflare Pages).
   Done when: opened from disk, two copies connect and send a file, or what a `file:` page cannot do is under Known issues.
76. W: remove deploy scripts, `VITE_SIGNAL_HOST`, `PAGES_PROJECT`, `_headers` and `DEPLOY.md`; update `release.yml`, `release.mjs`, `RELEASING.md`, README and CLAUDE.md.
   Done when: a search for `cloudflare`, `wrangler` and `VITE_SIGNAL_HOST` finds only history and design docs, and `test:quick` passes.
77. W: About screen says who can see what (relays, DHT, Nostr, Tor, STUN) instead of Cloudflare; add a privacy page and licence link; run `check:dev` in CI. The `settings.spec.ts` line expecting "Cloudflare" changes with it (owner decision).
   Done when: an e2e test finds them and `ci.yml` runs `check:dev`.
78. C and W: two copies of the built app on one PC send a file over iroh (test-only way past the single-instance lock, left out of release builds); time it.
   Done when: a scripted run verifies the file at 500 MB/s or more, or the reason is under Known issues.
79. [hard] C and W: security review of pairing, records, relays, Tor, Nearby, file paths and what a peer can send.
   Done when: findings are fixed, or listed under Known issues as NEEDS HUMAN.
80. C and W check: `test:full`, every stage once.
   Done when: all stages pass, or each failure is under Known issues.

N: the new features (details in OVERNIGHT.md, Tier 1)

81. N1: colour tokens for the dark and light "fiber-optic" themes.
   Done when: `npm run contrast` and `test:quick` pass.
82. N1: glowing fiber strands between desks, with travelling tips; animation pauses when the tab is hidden.
   Done when: a test shows the animation stops when hidden.
83. N1: the "bloom" burst on file arrival, gradient wordmark, glowing primary buttons, and "Reduce effects" turning them static.
   Done when: `test:quick` passes with Reduce effects covered.
84. N1: screenshots (desktop and phone, both themes) reviewed, and a frame-rate trace of the room.
   Done when: 55 fps or more is recorded and `budget` passes.
85. N2: scale desks, avatars and furniture so rooms of 1–8 look full.
   Done when: screenshots with 1, 2, 4 and 8 people are reviewed and `fits.spec.ts` passes.
86. N2: waiting people stand at the door; connecting people walk to their desk (no separate card).
   Done when: e2e tests cover both.
87. N2: empty room shows the code and "Share this code"; send bar says "Waiting for someone to join"; a lone device is auto-picked.
   Done when: an e2e test covers the empty state and auto-pick.
88. [hard] N3: contacts stored only on the device ("Save to my people"; linked devices automatic) and a People list.
   Done when: unit tests pass and contacts survive a reload in e2e.
89. N3: presence (Available, Open now, Offline) on cards and desks, from the C4 and C5 records.
   Done when: e2e shows Offline, then Open now, then Offline.
90. N3: the offline send queue on the sender's device, surviving reloads.
   Done when: unit tests cover queue, cancel and reload (copy on web, reference on desktop).
91. N3: send the queue when both are online; queued parcels and card in the room.
   Done when: e2e queues while the other is closed, reloads the sender, and the files arrive and verify.
92. [hard] N3: open a 1-on-1 with a contact without a room code.
   Done when: e2e covers it and what reaches relays holds no names, keys or filenames.
93. N4: tray icon, close hides to tray, single instance.
   Done when: unit tests for close behaviour pass and the desktop build succeeds.
94. N4: launch at login (on by default, explained on first run) and the tray menu.
   Done when: the toggle persists and the desktop build succeeds.
95. N4: tray states (unread, receiving, do not disturb); no room animation while hidden.
   Done when: unit tests cover the state choice.
96. N4: receive while hidden: native notification for approval, auto-accepted files saved to the download folder.
   Done when: tests cover the rules and the desktop build succeeds.
97. N4: macOS and Linux tray code in CI; script a launch of the built Windows app and measure idle CPU and RAM.
   Done when: numbers are in the Done line, and anything unscriptable is under Known issues as NEEDS HUMAN.
98. [hard] N5: accept rules per OVERNIGHT.md "Owner decisions": ask first for everyone except your own linked devices; "Always accept from <name>".
   Done when: e2e shows an unknown person needs Accept, a linked device doesn't, and "Always accept" persists; queued files follow the same rules.
99. N check: `test:full`, every stage once.
   Done when: all stages pass, or each failure is under Known issues.

A: updates

100. A15-finish: build the desktop app with updater artifacts off, then `test:full` (includes the large-file tests).
   Done when: the build succeeds and all stages pass.

F: finish

119. F: Safari database fallback: save large files without holding them in memory, or write down why it can't.
   Done when: a unit test covers it, or the limit is under Known issues as NEEDS HUMAN.
120. F: profile 100 small files (about 8 per second now) and fix what is cheap to fix.
   Done when: before and after numbers are in the Done line.
121. F: run the intermittent firefox tests (`scene.spec.ts` drag, `notify.spec.ts`, `settings.spec.ts` names) with `--repeat-each=5` and fix what fails.
   Done when: they pass 5 times each.
122. F: 10 GB transfer test (skip unless 45 GB is free), with memory measured.
   Done when: it verifies with each page under 500 MB, or the reason it was skipped is recorded.
123. F1: contrast, and regenerate every screenshot listed in OVERNIGHT.md F1.
   Done when: `npm run contrast` passes and each screenshot has been looked at.
124. F2: pr-review-toolkit on the branch; fix real issues.
   Done when: findings are fixed or noted, and `test:quick` passes.
125. F2: rebuild the desktop app; write `TESTING.md` (the hand tests in `docs/connectivity.md`) and `MORNING.md` (contents in OVERNIGHT.md F2).
   Done when: both files exist and the build succeeds.

Nice-to-have extras (B, G, L) come last, so core work and connectivity are done first. Order is by position, not number.

B: extras (spec sections 5, 6, 8)

101. B1: connection line styles by time connected, and transfer tiers with a skippable celebration, as fiber strands.
   Done when: seeded counts render the right style and tier.
102. B1: profile badge and Achievements page (about 15).
   Done when: tests pass and a capture shows no counters leave the device.
103. [hard] B3: folder send, keeping structure, rejecting `..` and absolute paths, keeping both on a name clash.
   Done when: e2e sends 500 files intact and unit tests reject unsafe paths.
104. B3: "Send this first" and "Saved" receipts per device.
   Done when: e2e covers both.
105. B3: "Send again" and "Rename for this transfer".
   Done when: e2e covers both.
106. B4: send a private copy (strip EXIF and GPS, preview what's removed).
   Done when: unit tests on fixture images show GPS gone.
107. B4: crop or cover with solid blocks, flattened.
   Done when: tests show pixels outside the cover unchanged.
108. B4: clean a link (`utm_*`, `fbclid`, `gclid`), leaving signed or unknown parameters.
   Done when: unit tests pass.
109. B5: bandwidth cap and pause on metered connections.
   Done when: a test shows the cap limits measured throughput.
110. B5: desktop save location with "Show in Explorer/Finder"; history local and clearable.
   Done when: the location persists and clearing is tested.
111. B check: `test:full`, every stage once.
   Done when: all stages pass, or each failure is under Known issues.

G: guest pass

112. [hard] G: guest pass (one-use, expiring invite link for one transfer).
   Done when: e2e shows it works once and is refused after use or expiry.
113. G check: `test:full`, every stage once.
   Done when: all stages pass, or each failure is under Known issues.

L: the spec's "Later" extras (owner decision 2026-12-07)

114. L: smaller copy of an image before sending, converted on the device, with the output size shown first.
   Done when: unit tests pass and the original is untouched.
115. L: smaller copy of a video using only what the browser provides (no large dependency).
   Done when: it works where supported and is hidden elsewhere, or why it cannot be done is recorded under Known issues as NEEDS HUMAN.
116. L: contact sheet and video preview: send previews first, originals on request.
   Done when: e2e shows previews arriving and an original sent only when asked for.
117. L: pack a handoff: files plus a "start here" note as one encrypted delivery.
   Done when: e2e shows the note and files arriving together.
118. L: check: `test:full`, every stage once.
   Done when: all stages pass, or each failure is under Known issues.

FINISH

126. FINAL: run npm run test:full once, fix any failures, review Known issues, update README. Done when: test:full passes, Known issues lists only things that need a human decision. Then write ALL WORK COMPLETE at the top of PROGRESS.md and commit.

## Known issues
**Open (a step above handles each)**
- Item 36 blocked (2026-12-08): `npm run bench:native` (`net/examples/native_bench.rs`, 1 GiB, in four files, on loopback, this PC: 16 threads) is written and runs, but nothing reaches 500 MB/s, and the disk isn't the limit. Numbers (3 runs, within 5%): disk write with sync **1,108 MB/s**, read 6,093 (cache); QUIC alone, memory to memory: **1 stream 162 MB/s, 4 streams of one connection 156, 4 connections 418** (2 connections 301, 8 connections 362); file to file with both layers: **1 stream 140 MB/s, 4 streams 141**. Sealing (918 MB/s, item 34) and the disk are far above it: the limit is iroh's QUIC on this PC, about 150,000 packets of 1,452 bytes a second per connection (its connection stats). Bigger stream and send windows, fewer ACKs (ACK frequency), and allowing bigger packets on loopback changed nothing; everything at `opt-level = 3` gave 168 against 162. So 4 streams don't help and weren't kept (a transfer stays one stream); 4 connections do (item 36a). Even then one pair of endpoints peaks near 420 MB/s raw here, so 500 MB/s on one PC needs iroh itself to be faster (UDP segmentation offload on Windows, which can't be checked from here), or a two-machine run (the owner's later hand test, target 150 MB/s or more), where Windows loopback isn't involved. Item 36a (done) runs a transfer over 4 connections: file to file now 173 to 294 MB/s here, still under 500.
- `test:quick` runs 4 browsers at once, so timing tests can fail there and pass on their one rerun alone. Seen: `connect.spec.ts` relay-to-direct mid-file, `scene.spec.ts` device merge drag and "desks never overlap", once `recipients.spec.ts` lone device (no desk after the reload; 8/8 passes since), and once (item 25 run) `several-files.spec.ts` (no desk within 20 s). Once (Q14 run) the dev server stopped answering partway and every later test failed to connect; cause not found, not seen in the next two runs.
- With "Direct only" and no direct path, the other side only sees "isn't answering". (goes away when C7 removes the setting)
- Safari database fallback: saving a large file loads it into memory. (step 119)
- 100 small files manage about 8 per second, not profiled. (step 120)
- Intermittent in firefox during P1–P3: `scene.spec.ts` drag, `notify.spec.ts`, `settings.spec.ts` names. (step 121)

**NEEDS HUMAN: decisions**
- iPhone distribution: the App Store needs $99 a year and a free install expires after 7 days. Ask whether your university is in Apple's iOS Developer University Program, then decide.
- Download hosting: installers, updates and the web client need some host account. The release workflow and updater now point at GitHub. Where should they live?
- Browsers and trust: a browser has neither Tor nor Nearby, and new contacts and room guests are Untrusted. May browser sessions use direct and relay paths (showing your IP), or should they only reach Trusted contacts?
- Installer budget (12 MB): iroh, Arti, the relay server and bridge programs are unlikely to fit. New budget, or download bridges only when needed?
- "Always hide Tor use" and the optional home relay are user choices, beyond "only Trust and Private mode". Keep both?
- Arti's restricted discovery is an experimental feature. Use it anyway (the plan does)?
- SPAKE2: keep the current `spake2` crate (not RFC 9382 wire format, unaudited; the plan does), or switch?
- Web Push (old B2) needed a Worker. Drop it, or have the desktop app send pushes straight to the push service?
- Bluetooth (old C2) is not in the design, so it left Next. Confirm. If so, may the unused scan-only spike go too (`bluetooth.rs`, `docs/bluetooth.md`, and the `btleplug`, `uuid`, `futures`, `tokio` crates only it uses)?
- Phone apps: no C item builds a full phone app, and iOS needs a Mac. Add a milestone?

**NEEDS HUMAN: hand tests to run** (note the path chosen and MB/s for each pair)
- [ ] Install `desktop/src-tauri/target/release/bundle/nsis/Bloop_0.1.0_x64-setup.exe` and check the app opens (step 20 changed its startup; the run was not allowed to launch it).
- [x] On eduroam, run the diagnostics (iroh-doctor until C14 exists): UDP out yes or no, public IPv6 yes or no, NAT type, relay latency.
- [x] Repeat on phone mobile data.
- [ ] Repeat on a home Wi-Fi network.
- [ ] Transfer eduroam to mobile data.
- [ ] Transfer eduroam to a home network.
- [ ] Transfer eduroam to eduroam, different buildings.
- [ ] Transfer eduroam to eduroam, same room, with Nearby off, then with Nearby on.
- [ ] Nearby: Windows to iPhone, Windows to Android, iPhone to Android.
- [ ] Block n0's relays in the Windows hosts file and confirm a transfer still finishes through the home relay or Tor.
- [ ] Private mode on eduroam, first without bridges, then with Snowflake or WebTunnel.
- [ ] Capsule: export to a USB stick, import on the other device, and confirm a third device cannot open it.
- [ ] Real iPhone install and transfer.

**NEEDS HUMAN: earlier**
- NEEDS HUMAN: no real iPhone or Safari has been tried. Run Settings > Connection test on the iPhone and paste the report.
  Do it later yourself; nothing to answer now
- NEEDS HUMAN: the setting on the owner's PC that blocked the direct link is unconfirmed. "Copy debug info" shows it.
  Later: click "Copy debug info" and paste it into a run
- NEEDS HUMAN: direct speed in the browser is 17–28 MB/s, not the 40 target; a bare data channel is no faster here.
  The desktop path is replaced by iroh. Two-machine test later by me (target 150 MB/s or more; 10 Gb if available).
- NEEDS HUMAN: a 2 GB transfer keeps each page under 500 MB, but the whole browser reaches about 850 MB. Does the budget mean the page?
  Budget means per page. Accept.
- NEEDS HUMAN: releasing needs a GitHub repository, the updater public key and `OWNER/REPO` in `tauri.conf.json` (`RELEASING.md`). No Cloudflare deploy any more.
  Do it manually later; runs should not attempt it.
