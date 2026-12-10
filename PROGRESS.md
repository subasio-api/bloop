# Bloop run 4 progress

## Done
- Items 1–45 (A1–A15, P1–P5, Q1–Q18, C1–C7, desktop native file layer/offer/fetch/pause/resume/cancel/queue/accept rules): completed and committed. Full history: `git show HEAD:PROGRESS.md`.
- 46. [hard] C8: home relay trust spike: apps pin the relay's certificate (proven, `net/tests/relay_pin.rs`, 4 tests); browsers can only use a public certificate (finding below).
- 47. [hard] C9: home relay in the desktop app (`net/src/home_relay.rs`, `relay_trust.rs`; desktop `home_relay_start`/`stop`/`status`, off at launch): HTTPS on a TCP port the router is asked to forward, plaintext probe on loopback only, no UDP; one self-signed certificate in the vault so the pin survives restarts. Tests: 7 in `net/tests/relay_pin.rs` (pin trust, restart, port freed on stop, damaged certificate) and the desktop switch test. Desktop build OK: NSIS installer 6.2 MB, MSI 8.3 MB. Until item 48 it admits any endpoint, and no screen turns it on yet.
- 48. [hard] C9: the home relay serves only its `Admitted` endpoints (checked after the relay handshake proves the id; the set is replaced as ids change daily), and `watch_routes` takes the home relay URLs, so a path through one is `HomeRelay`, which the racer ranks above n0. `net/tests/home_relay.rs`: owner on its home relay, contact on an n0 stand-in, UDP off: a 3 MB file arrives and verifies and the racer ends on `HomeRelay` by itself; a stranger with the same address and pin is refused while the contact gets through (checked by mutation: admitting everyone fails the test). The desktop switch serves nobody until its set is filled (see Known issues).
- 49. [hard] C10: Tor inside the app through `arti-client` 0.49 (`net/src/tor.rs`; restricted discovery and the client key calls are experimental features, used as the plan says: owner question below): `Tor::start` bootstraps with state and cache in the app's folder, `serve` runs an onion service whose descriptor only listed contacts' `DiscoverySecret`s can read (`onion.rs`), `connect` opens a stream to it. Live test `net/tests/tor.rs` (ignored by default, needs the internet; run twice): two clients bootstrap in 3–5 s, the service is reachable in 10–13 s, the contact sends 10 MB and gets back the matching BLAKE3 hash (22 s and 40 s: 0.26–0.47 MB/s), and a client with an unlisted secret is refused ("provided authentication was incorrect"). Unit tests for keys, the service settings and addresses; `cargo test` for `net/` and the desktop pass.
- 50. [hard] C10: Tor as a path and Private mode. The same QUIC connection runs over Tor as an iroh custom transport (`tor_transport.rs`: packets framed on one onion stream per contact; iroh's `unstable-custom-transports` feature), ranked last by Bloop's path selector (`path_rank.rs`: IP, then relays, then Tor), and opened only when the racer says so (`tor_route.rs` `connect_racing`: after `tor_after` with no direct path, at once in Private mode, closed when a direct path carries the connection). Private mode: `private_builder` binds no UDP socket, relay or port mapping; the dialed address keeps only Tor; `RendezvousLookup::private` reaches Nostr through Tor's exits only (`NostrRelays::through`, `Tor` is an `OutDialer`), no DHT and no local network, and publishes just the endpoint id and onion address for every contact (`Record::private`), which the lookup answers to iroh as a Tor address. Tests with an in-process stand-in for the Tor network (`net/tests/tor_path.rs`, 3): UDP off and the only relay unreachable, the racer opens Tor after 500 ms by itself and a 2 MB file arrives whole, `Use(Tor)`; no onion service is dialed before Tor's turn; Private mode has no bound socket, never tries the IP and relay it is given, carries a file over Tor paths only and starts nothing but Tor. `net/tests/private_lookup.rs`: a Private-mode record is stored and found only through the exit stand-in (the relay URL names a dead port), holds no IP or relay even for a Trusted contact, and resolves to the Tor address only. Full `net/` suite and desktop tests pass.

- 52. [hard] C10: trust enforced in `net/` for the app: Untrusted contacts get only Tor and Nearby. The app runs a second, shielded endpoint built like Private mode's (no UDP socket, relay or port mapping; Tor only, its own onion service), so it has no IP address to give out, QUIC's address frames included. Untrusted contacts' records name it (`RendezvousLookup::set_shield`, `shield.rs` `record_for`), offers to them come from its outbox (tickets hold only Tor), and they are reached from it with Nearby and Tor only (`face_for`, `racer_for`); Private mode shields everyone; Trusted contacts keep the open endpoint. `lookup.rs` split (reading side `lookup/find.rs`, 262 + 79 lines); `onion_id` exported. Test `net/tests/trust.rs` (real local Nostr relay, stand-in Tor): Bob, Untrusted, finds a record with the shielded endpoint, its onion and no IP or relay; dialing from his shielded endpoint with an IP address and a relay also handed to him, he connects over Tor only, the ticket holds only a Tor address, a 700 kB file arrives whole, a UDP socket and a TCP listener standing at that IP address and relay see nothing, and neither endpoint holds a socket; once Trusted, his record names the open endpoint with its IP address. Unit tests for the policy and the records. Full `net/` suite and desktop tests pass. Browser peers wait for the owner (NEEDS HUMAN "Browsers and trust"); desktop wiring in Known issues.

- 53. C11: Windows Wi-Fi Direct legacy access point (`desktop/src-tauri/src/native/nearby/`; commands `nearby_start`/`stop`/`status`, off at launch): each start makes a new name (`Bloop-XXXX`) and a 16-character password (80 bits, no look-alikes) and asks Windows' `WiFiDirectAdvertisementPublisher` (autonomous group owner, legacy settings) for the network, returning only once it reports Started (10 s limit; Mobile Hotspot being on is reported as the refusal); stopping or quitting takes it down and forgets the credentials; other systems say it is Windows-only. 5 unit tests with a stand-in driver; the real driver was started and stopped on this PC (`cargo test --lib -- --ignored wifi_direct`, passes). The cross-device join is a hand test (owner). Desktop `--lib`: 15 passed (one older pause test timed out once under load; it passed alone and on the rerun).
- 54. [hard] C11: Nearby. `net/`: the join code `BLOOPN1…` holds the network name, password, a one-time secret and the host's IPv4 addresses on that network (`nearby_code.rs`; 4 unit tests: round trip, new secret each time, damaged or foreign codes refused, no code without an address); a one-time Nearby endpoint on that link pairs with the code's secret and carries offers (`nearby.rs`). `net/tests/nearby.rs`: with no relay, DHT, Nostr or internet reachable, a file crosses the link on loopback and verifies; a used code pairs only its own device. Desktop (`native/nearby/session.rs`, `station.rs`, `wlan.rs`; commands `nearby_start`/`join`/`stop`/`status`/`offer`/`accept`, event `bloop-nearby`): the joiner remembers its network, joins the Nearby one, pairs, and afterwards forgets it and rejoins the old one, also when joining or pairing fails, forgetting fails, or the app quits (session and station tests with stand-in Wi-Fi). Screen `/nearby` (`web/src/ui/nearby/`, app only; Home shows the button only in the app): make a network and show its QR code, or scan or paste one and join; then the safety number, send, accept with progress, and "End and go back to <network>". Unit tests for the screen state; `e2e/nearby.spec.ts` checks the browser shows no Nearby button and explains it needs the app. Lint, `npm test` (303), `test:quick -- nearby`, budget (initial JS 82.4 kB), `net/` Nearby tests and desktop `--lib` (25 passed, 2 need real Wi-Fi) pass. One `test:quick` run reported an unhandled vitest error with all 303 tests passing; it did not happen again in three runs. Real Wi-Fi between two devices is a hand test (owner).
- 58. C12: iOS Wi-Fi Aware plugin written, not built (no Mac here): Swift package `mobile/ios/BloopWifiAware/`: `ServiceName` (public service name `bloop-` plus a hash of the join code's one-time secret, so it holds no secret and differs each session), `AwareSession` (host, join, stop; refuses unsupported phones and a second start; stops the radio on failure) over an `AwareRadio` protocol, and `SystemRadio` (compiles to "unsupported" without the WiFiAware framework). 10 XCTests with a fake radio, unrun. The real framework calls inside `SystemRadio` are still a stub; see NEEDS HUMAN.
- 59. [hard] C13: Capsule. A `.beam` file is a random salt, then equal-size records (64 KiB plain each, a used-byte count, zero padded) sealed with the file layer's ciphers under a key made with HKDF-SHA256 from the pair secret, the salt and both identity keys (sender, then receiver); each record's nonce is its number and its associated data the salt, number and "last" flag, so records can't be dropped, repeated, reordered or cut off (`net/src/capsule.rs`, `capsule_error.rs`). Nothing in it is readable: no magic, names, identity keys or sizes beyond the total rounded to a record; the reader tries each contact's key (and both ciphers) on the first record, and the one that opens it says who sent it. Inside is the file layer, as a live transfer: a random transfer key, the sealed manifest, then every part (`capsule_files.rs`, `export_capsule`, `import_capsule`; files saved as `IncomingFiles` does). The racer now says `OfferCapsule` once nothing has been up for `capsule_after` (60 s; Tor has its turn first), and `connect_or_capsule` (`reach.rs`) connects or gives up for a Capsule, closing Tor again (`connect_racing` now also closes Tor when an attempt fails or is dropped). `racer.rs` tests moved to `racer_tests.rs`. Tests: 5 record unit tests (any length, both ciphers; nothing readable; wrong secret, swapped direction, other identities refused; changed, reordered, repeated, cut and extended refused), a racer unit test, and `net/tests/capsule.rs` (4): identities paired by code, a folder with a 17 MiB file, a small one, an empty one and an empty folder goes Alice → Bob and arrives whole; Carol, Bob with only Carol's key, Alice reading it as Bob's, and a wrong secret all get `NotForYou` and nothing saved; a changed or cut Capsule leaves only files that checked out; with UDP off, the relay dead and Tor blocked, `connect_or_capsule` tries Tor, offers a Capsule by itself after its wait (2 s in the test), and the Capsule made then imports and verifies; with Tor reachable no Capsule is offered. Full `net/` suite (by test file, since the whole runs over 10 minutes) and desktop `--lib` (25 passed) pass. Desktop screen: Known issues.
- 60. C14: connection test in Rust (`net/src/diagnose.rs`, `run_connection_test(&Targets)`): asks public account-free STUN servers over UDP for IPv4 and IPv6 (one socket per family, so differing outside ports mean a hard NAT, equal ones an easy NAT, under two answers unknown), opens TCP to each relay's port 443 (count and quickest time) and to Tor's directory authorities (plain Tor reachable or not). The `Report` holds only yes/no/ms (the addresses STUN returns are never kept); `save`/`load` keep it in a file on the device only. `tokio` gets `net` and `futures-util` `alloc` (both already in the tree). Tests `net/tests/diagnose.rs` (6, loopback: local STUN responders and listeners; easy, hard and unknown NAT; UDP, relays and Tor blocked; IPv6 vs IPv4; saved report holds no address and a damaged file loads as none). The public relay hostnames and authority addresses are defaults not yet checked on the live internet (hand test below).
- 61. C14: diagnostics joined with the self-test. `Report::text()` words each answer (UDP over IPv4 and IPv6, NAT, relays reached and quickest time, Tor without bridges) and holds no address; the desktop command `connection_test` runs it, saves the answers to `connection-test.txt` in the app's folder only, and returns the text. Settings' self-test (`ui/SelfTest.tsx`) runs it beside the steps in the app (`platform/connectionTest.ts`, null in a browser), shows it under the steps, and "Copy report" ends with it (`formatSelfTest`'s new `network` argument). Tests: `net/tests/diagnose.rs` now 7 (the text says each answer for a hard-NAT/one-relay/no-Tor network and a fully blocked one, and has no IPv4 or IPv6 address), unit tests for the joined report and the browser/app switch (`npm test` 306), `test:quick -- selftest` (3), lint, budget (initial JS 82.4 kB), desktop `--lib` (25 passed). The screen itself in the real app is a hand test.
- 61a. [hard] C check: hostile networks, `net/tests/hostile.rs` (5), each reaching the contact with `connect_or_capsule` and a Trusted contact's racer settings, no route chosen, and checking the file byte for byte: **UDP fully blocked** (the contact's packets go to a UDP black hole that swallows them, which the test checks; relay and Tor up): the relay carries it; **only the relay's TCP port open** (a TCP-only iroh relay on loopback standing for 443; UDP black-holed; Tor blocked every way, bridges included, all three tried): the relay; **UDP, relays and plain Tor blocked**: each side's Tor moves to WebTunnel by itself and Tor carries it; **no internet** (Nearby endpoints on loopback, relay dead, Tor unreachable): paired by join code, the racer reaches the owner over the link (a direct-class path, every path loopback; see Known issues on the Nearby label); **no live path at all**: the racer offers a Capsule by itself after Tor's turn, and the Capsule opens and verifies. Checked by mutation (Tor's turn never coming fails the bridge and Capsule tests); three runs in a row pass (5 s). Shared helpers: `tests/common/censor.rs` (moved from `tor_bridges.rs`, assertions unchanged), `tests/common/relay_net.rs`. `test:full -- base` had been running out of time (whole `net/` suite about 8 minutes; `transfer.rs`'s 1 GiB and 10,000-file tests alone take 346 s), so those two now have their own stage `rust-big`; `base` runs everything else, the new tests included: **base passed (188 s), rust-big passed (369 s)**.

- 62. W: signaling sits behind one interface (`transport/signalSocket.ts`: `SignalSocket`, with the Worker as its first implementation `workerSocket`). `Signaling` and the self-test `End` use it; only that file imports `partysocket`. Lint, `npm test` (306) and `test:quick` pass (one person-card check failed once and passed on the automatic rerun).

- 63. [hard] W: signaling over public Nostr relays (`web/src/transport/nostr/`; `signalSocket.ts` `nostrSocket`, loaded only when used; on when `VITE_NOSTR_RELAYS` lists relays, or in dev builds `bloop-test-nostr`; the Worker stays the default until item 66). The whole room code goes through PBKDF2-SHA256 (300,000 rounds) into a 128-bit topic and an AES-256-GCM key (`roomKeys.ts`); every event is ephemeral kind 23571, tagged only with that topic, its content the sealed body (bound to the topic and the signer), signed by a secp256k1 key made for that session (`event.ts`, NIP-01 id and Schnorr signature, checked on receipt; `relays.ts` sends to every relay, drops copies). `NostrRoom` (`room.ts`, pure) keeps the room among the devices and hands the app the Worker's messages: hellos, answers and heartbeats (15 s; gone after 50 s or a goodbye), the host's Allow and Deny, admits, the lock, kicks, handshake messages only between devices that may see each other, "no such room" after 12 s of silence; PAKE still runs before any SDP, unchanged. Nostr carries no relay frames, so the session needs the direct link there (`SignalSocket.frames`, `Routes.canRelay`). Tests: 10 room unit tests and 5 for events and keys; `e2e/nostr.spec.ts` with a local NIP-01 relay that checks every signature (`e2e/nostrRelay.ts`, `ws` dev dependency) and the Worker's socket blocked: the host creates a room, the guest waits, the host taps Allow, both see each other and a chat message arrives; the relay saw ≥ 2 signing keys, one hex topic, base64 content, and no code words, handshake words, names or chat in the frames or the decoded contents (checked by mutation: without the Nostr setting the test fails). Lint, `npm test` (321), budget (initial JS 82.4 kB, room chunk 79.2 kB, Nostr socket 7.4 kB lazy), `test:quick` (123 passed; one person-card check failed once in the parallel run and passed on its rerun and on a whole second run).
- 64. [hard] W: the same over WebSocket (WebTorrent) trackers (`web/src/transport/tracker/`; `signalSocket.ts` `trackerSocket`, lazy; on when `VITE_TRACKERS` lists trackers, or in dev `bloop-test-trackers`; Nostr first if both are set, until item 66). The same room (`DeviceRoom`, renamed from `NostrRoom`, shared from `nostr/room.ts`) and the same code-made topic and key; the swarm's info hash is 20 bytes of SHA-256 over the topic (`infoHash`). A tracker forwards offers to peers in the swarm and an answer to the peer it names, so each sealed body rides in the `sdp` field of an offer or answer shaped as public trackers check (`{type: 'offer' | 'answer', sdp}`), bound to the sender's tracker id, which is new each session: a hello goes out as offers (at most every 30 s), and everything else as answers to the devices heard from (directed messages to the one device). Copies through several trackers are dropped. Tests: an info-hash unit test; `e2e/tracker.spec.ts` with a local tracker that checks message shapes as public ones do (`e2e/trackerServer.ts`) and the Worker blocked: create, wait, Allow, both see each other, a chat message arrives; the tracker saw one swarm, ≥ 2 peer ids, base64 bodies, and nothing readable in the frames or the decoded bodies (checked by mutation: without the setting the test fails). Lint, `npm test` (322), budget (initial JS 82.4 kB, room chunk 79.2 kB; tracker socket 1.7 kB lazy), `test:quick` (124 passed; one test failed in the parallel run and passed on its rerun).
- 65. [hard] W: with Nostr or trackers, the host enforces what the Worker did (`nostr/keeper.ts` `Keeper`, rules in `hostRules.ts`, memory in `hostMemory.ts`; `DeviceRoom` uses them). Only the host decides: it holds the token (128 bits, compared in constant time, never sent), who it let in, the lock and wrong-code reports; members forward a wrong code to the host (`bad`), and only reports from devices it let in count; after three the room takes nobody new; at most `MAX_PEERS`; newcomers may knock 5 times a minute per signing key or tracker id and 30 a minute together; a device it hasn't met must start with a hello. Others believe only the first device answering as the host, until it leaves, and only devices that host let in (an `a` flag alone no longer admits anyone). Seats across reloads: the host keeps its state in `localStorage` under the room's topic (never the code); a reloaded guest is let back in without asking, and a reloaded host with its token is the host again with its room, lock and let-in devices (forgotten after `EMPTY_MS` as the Worker's room was, the token after a day); a token this device didn't make for this room is not the host. Tests: `hostRules.test.ts` runs every case of `admit.test.ts` and `lock.test.ts` against the host logic (9), `hostRoom.test.ts` (9: three wrong codes, a waiting device can't report, room size, knock limit, reloaded host, foreign token, a second "host", "let in" claims, hello first), `hostMemory.test.ts` (2), and a seat case in `room.test.ts` (room test net moved to `roomTestNet.ts`); `e2e/nostr.spec.ts` adds: guest reloads, then host reloads, and both are back with no Allow asked (checked by mutation: a host that forgets who it let in fails). Lint, `npm test` (342), budget (initial JS 82.4 kB, room chunk 79.2 kB), `test:quick -- nostr tracker` (3 passed).

**C8 finding (item 46, 2026-12-09)**
- **Apps: pin at pairing. Works.** iroh 1.6 takes one TLS setting for all of an endpoint's relays (`CaTlsConfig`). `CaTlsConfig::custom_server_cert_verifier` takes our own verifier: a pinned home relay address is checked only against the SHA-256 of its certificate (sent at pairing), and every other relay (n0) against the Mozilla roots as today. The handshake signature is still checked with the pinned key. Tested against a real iroh relay reached by IPv4 address with a self-signed certificate: the right pin connects; a different certificate at that address is refused; an unpinned address with a self-signed certificate is refused (and so is today's setting). No CA, no account, and the address only ever goes to the paired contact.
- **The relay side fits C9.** iroh-relay's `CertConfig::Manual` takes any rustls server config (the home relay keeps one self-signed certificate), and its `AccessControl::on_connect` gets the client's endpoint id, proven by the relay handshake, which is where "only the owner's contacts" goes.
- **IPv6 addresses don't work in iroh 1.6.** The relay client uses the URL host as written (`[::1]`, with brackets) as the TLS name, which rustls rejects, so the relay is never reached, pinned or not (a test records this). A home relay is published by its IPv4 address until iroh fixes it.
- **Browsers: only a publicly trusted certificate.** A browser WebSocket cannot be given a pin, and a self-signed one would need the person to click through a warning. The only browser API that takes certificate hashes is WebTransport (`serverCertificateHashes`, short-lived certificates only), and iroh-relay speaks WebSocket, not WebTransport. So browsers need the Let's Encrypt IP certificate, which has three problems: (1) iroh-relay's own Let's Encrypt mode (`tokio-rustls-acme` 0.11) only asks for DNS names, so Beam would need its own ACME client (a new dependency, not chosen here); (2) Let's Encrypt must reach the home PC on TCP 80 or 443 at a public IPv4 address (port mapping; impossible behind carrier-grade NAT), and the certificate must be renewed every few days and again whenever the address changes; (3) **every certificate is published in the public Certificate Transparency logs with the home IP address in readable form**, which breaks "never publish IP addresses in readable form". Owner question below.
- **For C9 (items 47–48):** build the home relay with the pinned certificate for apps. Browsers keep using n0's relays and the old relay. Add the Let's Encrypt certificate only if the owner accepts (3).

## In progress

## Next
C: account-free connectivity (`docs/connectivity.md`; read its Verification notes first). The old path stays until its replacement works.

**Hand test gate before C4: DONE** (iroh-doctor, 2026-12-07). C4 to C14 may start.
- eduroam: UDP v4 yes, IPv6 no, NAT mapping varies by destination (hard NAT), nearest n0 relay use1 ~23 ms.
- Phone hotspot (mobile data): UDP v4 yes, IPv6 no, easy NAT, use1 ~49 ms.
- Home Wi-Fi: not tested yet.
- Expected: eduroam to an easy-NAT network hole punches directly (iroh 1.0, hard + easy); eduroam to eduroam needs relay or Tor; same campus uses Nearby. No design change.
- One campus only: no path or fallback is removed, simplified or moved down because of this.

51. [hard] [blocked] C10: bridges: ship the helper programs on desktop, switch to WebTunnel then Snowflake when plain Tor is blocked, and "Always hide Tor use". Switching and the setting are done (Known issues: item 51); left: ship the helpers, installer size, live bridge test.
   Done when: with plain Tor blocked in a test it switches by itself and a file arrives and verifies; installer size is in the Done line.
36. [hard] [blocked] C6: `npm run bench:native`, file to file with both encryption layers; try 1 and 4 streams and keep parallel only if it helps.
   Done when: at least 500 MB/s is recorded, or the numbers show the disk is the limit.
55. [blocked] C12: Tauri Android project that builds with `net/` inside. If the Android SDK is missing, record it under NEEDS HUMAN.
   Done when: a debug APK builds, or the missing tool is recorded.
56. [blocked] C12: Android Wi-Fi Aware plugin (Kotlin).
   Done when: it builds and its unit tests pass.
57. [blocked] C12: Android local-only hotspot fallback.
   Done when: it builds and its unit tests pass.
W: leave Cloudflare, one step at a time (every step keeps `test:quick` passing and the app connecting)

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
   Done when: e2e queues while the other is closed, reloads the sender, and the files arrive and verify; a unit test covers it app to app over iroh too.
92. [hard] N3: open a 1-on-1 with a contact without a room code.
   Done when: e2e covers it and what reaches relays holds no names, keys or filenames.
93. N4: tray icon, close hides to tray, single instance.
   Done when: unit tests for close behaviour pass and the desktop build succeeds.
94. N4: launch at login (on by default, explained on first run) and the tray menu.
   Done when: the toggle persists and the desktop build succeeds.
95. N4: tray states (unread, receiving, do not disturb); no room animation while hidden.
   Done when: unit tests cover the state choice.
96. N4: receive while hidden: native notification for approval, auto-accepted files saved to the download folder.
   Done when: tests cover the rules (app to app over iroh too) and the desktop build succeeds.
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
- Nostr and tracker signaling (items 63, 64; all four points hold for both; on trackers, copies are told apart by their sealed body, and how often public trackers let a peer announce is not known: Bloop announces at most every 30 s): (1) since item 65 the host enforces the Worker's rules, but who the host is rests on arrival order: members take the first device answering as the host. Someone with the code who answers a newcomer before the real host could pose as it to that newcomer (the safety number still differs); the Worker knew the creator from its token. A knock limit per signing key is weaker than per IP address, since keys are free; the room-wide cap of 30 a minute bounds it. (2) A room code is about 22 bits (a number and two of 256 words), so someone recording the topic can find the code offline; PBKDF2 makes each try cost 300,000 hashes, which slows a single machine but not a GPU farm. Knowing the code still needs the host's Allow and leaves the safety number to check, but the Worker's three-wrong-guesses lock does not apply to an offline search. Owner question below. (3) No relay frames over Nostr: with no direct link the session does not start (item 70 adds the iroh relay). (4) Events from several relays are taken in arrival order; a handshake message lost on one relay and late on another could arrive out of order (not seen with one relay). (steps 65, 66, 70)
- Nearby route (found in item 61a): `route_of` (`net/src/route_watch.rs`) never answers `Route::Nearby`. A path on the Nearby link is an address on that network (a private one on Wi-Fi Direct, loopback in tests), so the racer counts it as `Local`. Both are direct class (no third machine, Tor stays closed), so nothing is carried worse; only the label and the rank between the two are off. Telling them apart needs the Nearby link's addresses handed to the racer, as home relay URLs are. (step 79)
- Item 51 blocked (2026-12-09), switching done. `net/` now reaches Tor where it is blocked. `tor_access.rs`: the ladder (plain, then WebTunnel, then Snowflake; "Always hide Tor use" skips plain, and with no bridge to run Tor refuses to start rather than show itself), `start_first` (each way gets a time limit, since a censor often never answers; the first up wins), and `TorStarting` (the endpoint binds at once; a dial to an onion service waits until Tor is up). `bridges.rs`: helpers found beside the app (`lyrebird` for WebTunnel, `snowflake-client`), bridge lines (Snowflake's two public lines built in, copied from Arti 0.49's example, which takes them from tor-browser-build; no public WebTunnel lines exist, so that rung is skipped until one is added; plain and obfs4 lines are refused), and Arti's settings per way. `Tor::reach` moves one Arti client from way to way (reconfigure, then bootstrap), so the onion address and Tor's state stay. Arti features `bridge-client`, `pt-client` (adds `tor-ptmgr`). Tests: unit tests for the ladder, the time limits, the waiting dialer, lines and helpers, and a running Arti client taking each way's settings; `net/tests/tor_bridges.rs` (2): plain Tor blocked on both sides (WebTunnel too on the contact's), each side moves to a bridge by itself (owner WebTunnel, contact Snowflake) while its endpoint already waits, and a 1 MB file arrives whole on Tor through the racer; with "Always hide Tor use" plain Tor is never tried. The censor and the Tor network are in-process stand-ins (`tests/common/fake_tor.rs`, now shared with `tor_path.rs`). Full `net/` suite passes; the live plain Tor test still passes (10 MB in 41 s, 0.26 MB/s; stranger refused). **Blocked:** shipping needs the Tor Project's lyrebird and snowflake-client programs (from the tor-expert-bundle, or built with Go). This unattended run could not download files (`curl` needs approval) or run `go` (needs approval), so they are not in the desktop bundle (Tauri `externalBin`), the installer size is not measured, and the live bridge test (`a_contact_hiding_tor_use_reaches_the_owner_through_a_bridge` in `net/tests/tor.rs`, ignored; set `BLOOP_TOR_HELPERS` to the helpers' folder, optionally `BLOOP_WEBTUNNEL` to a bridge line) has not run. The built-in Snowflake lines are not checked against today's tor-browser-build list. The desktop app does not start Tor yet, so the setting has no switch on screen. (step 51)
- Item 36 blocked (2026-12-08): `npm run bench:native` (`net/examples/native_bench.rs`, 1 GiB, in four files, on loopback, this PC: 16 threads) is written and runs, but nothing reaches 500 MB/s, and the disk isn't the limit. Numbers (3 runs, within 5%): disk write with sync **1,108 MB/s**, read 6,093 (cache); QUIC alone, memory to memory: **1 stream 162 MB/s, 4 streams of one connection 156, 4 connections 418** (2 connections 301, 8 connections 362); file to file with both layers: **1 stream 140 MB/s, 4 streams 141**. Sealing (918 MB/s, item 34) and the disk are far above it: the limit is iroh's QUIC on this PC, about 150,000 packets of 1,452 bytes a second per connection (its connection stats). Bigger stream and send windows, fewer ACKs (ACK frequency), and allowing bigger packets on loopback changed nothing; everything at `opt-level = 3` gave 168 against 162. So 4 streams don't help and weren't kept (a transfer stays one stream); 4 connections do (item 36a). Even then one pair of endpoints peaks near 420 MB/s raw here, so 500 MB/s on one PC needs iroh itself to be faster (UDP segmentation offload on Windows, which can't be checked from here), or a two-machine run (the owner's later hand test, target 150 MB/s or more), where Windows loopback isn't involved. Item 36a (done) runs a transfer over 4 connections: file to file now 173 to 294 MB/s here, still under 500.
- `test:quick` runs 4 browsers at once, so timing tests can fail there and pass on their one rerun alone. Seen: `connect.spec.ts` relay-to-direct mid-file, `scene.spec.ts` device merge drag and "desks never overlap", once `recipients.spec.ts` lone device (no desk after the reload; 8/8 passes since), and once (item 25 run) `several-files.spec.ts` (no desk within 20 s). Once (Q14 run) the dev server stopped answering partway and every later test failed to connect; cause not found, not seen in the next two runs.
- Home relay not wired into the app yet (items 47–48 built and tested it in `net/`): the desktop's `Admitted` set is empty (it needs the owner's own endpoint id and contacts' current ids from their records, which arrive with contacts in the app, item 88/89), the app's endpoint does not list its home relay URL, records do not carry its pin, and no screen turns it on. Until then it refuses everyone. (step 88)
- Tor (item 49): Arti keeps the onion service's identity key and the discovery secrets in its own key store, plain files in the app's Tor folder (protected by file permissions only), not in the OS key store like the identity key. Discovery secrets can be derived from the pair secret again each start, but Arti 0.49 only takes them through that store. The live Tor test is `#[ignore]` (it needs the Tor network), so CI and `test:full -- base` do not run it; item 50's tests use an in-process stand-in for Tor instead, so QUIC over a real onion stream (`TorDialer`, `serve_paths`) and Nostr through a real exit are not run yet. (steps 79, 61a)
- Tor transport (item 50): iroh 1.6's `Endpoint::addr` leaves out custom-transport addresses, so a ticket from `Outbox::offer` holds no Tor address; contacts get it from the record's onion address (the lookup adds it). Item 52 gives Untrusted contacts the shielded endpoint and its own onion service.
- Capsule in the desktop app (item 59): `net/` has it all (`connect_or_capsule`, `export_capsule`, `import_capsule`), but the desktop has no contacts yet (as for trust, item 52), so no screen offers "Make a Capsule" or opens a `.beam` file; that comes with contacts (steps 88, 92). A Capsule that fails to import keeps the files that already checked out, as a live transfer does. The `.beam` file is written where the caller says; writing to a hidden name and renaming once finished is the caller's job.
- Trust in the desktop app (item 52): the desktop has no contacts and does not start Tor yet, so it runs no shielded endpoint; `net/` has the pieces (`face_for`, `racer_for`, `set_shield`, `private_builder`) for when contacts arrive. Its room path still puts the open endpoint's addresses in tickets for room peers, who already see its IP through the room's WebRTC: that is the browser question under NEEDS HUMAN. The open endpoint does not yet refuse a contact who learned its id while Trusted and was then made Untrusted; ids change daily, so it holds until the next day's id at most. (steps 88, 89)
- Desktop `pause_tests::a_cancel_from_either_side_leaves_no_partial_file` failed once in a full run (line 113, the sender had already cancelled) and passed alone and on the rerun. (step 121)
- Safari database fallback: saving a large file loads it into memory. (step 119)
- 100 small files manage about 8 per second, not profiled. (step 120)
- Intermittent in firefox during P1–P3: `scene.spec.ts` drag, `notify.spec.ts`, `settings.spec.ts` names. (step 121)

**NEEDS HUMAN: decisions**
- iPhone distribution: the App Store needs $99 a year and a free install expires after 7 days. Ask whether your university is in Apple's iOS Developer University Program, then decide.
- Download hosting: installers, updates and the web client need some host account. The release workflow and updater now point at GitHub. Where should they live?
- Browsers and trust: a browser has neither Tor nor Nearby, and new contacts and room guests are Untrusted. May browser sessions use direct and relay paths (showing your IP), or should they only reach Trusted contacts?
- Installer budget (12 MB): iroh, Arti, the relay server and bridge programs are unlikely to fit. New budget, or download bridges only when needed?
- Home relay for browsers (C8 finding above): a browser can only trust the home relay with a Let's Encrypt IP certificate, and every one is published in public Certificate Transparency logs with the home IP address readable. Allow that (opt-in, off by default), or keep browsers off home relays? Until you answer, home relays serve apps only.
- WebTunnel bridges: none are public. Where should Beam get lines: the user pastes one from bridges.torproject.org, a contact passes theirs on at pairing, or Beam asks the Tor Project's bridge service (Moat, which needs a domain-fronted request)? Until then only Snowflake runs by itself.
- May a run download the Tor Project's helper programs (tor-expert-bundle from dist.torproject.org, checked against its signature) or install Go to build them? Item 51 needs them to ship bridges.
- "Always hide Tor use" and the optional home relay are user choices, beyond "only Trust and Private mode". Keep both?
- Arti's restricted discovery is an experimental feature. Use it anyway (the plan does)?
- SPAKE2: keep the current `spake2` crate (not RFC 9382 wire format, unaudited; the plan does), or switch?
- Room codes on public Nostr relays (item 63): the code is short enough (about 22 bits) that anyone recording the relays can recover it offline from a room's topic, despite PBKDF2, and then knock with the right code (the host's Allow and the safety number still stop them). Keep today's codes, or make Nostr rooms' codes longer (a third word, or a longer number), or tag events with the number only (then rooms with the same number meet and fail each other's PAKE)? Until you answer, the topic comes from the whole code, as the plan says.
- Web Push (old B2) needed a Worker. Drop it, or have the desktop app send pushes straight to the push service?
- Bluetooth (old C2) is not in the design, so it left Next. Confirm. If so, may the unused scan-only spike go too (`bluetooth.rs`, `docs/bluetooth.md`, and the `btleplug`, `uuid`, `futures`, `tokio` crates only it uses)?
- Phone apps: no C item builds a full phone app, and iOS needs a Mac. Add a milestone?

- Android tools (items 55–57): this machine has no `java`, `adb` or `sdkmanager` on PATH, and the run may not read the Android SDK folder, so `tauri android init` and a debug APK cannot be built or checked. Install Android Studio (SDK, NDK, JDK 17), set `ANDROID_HOME`, `NDK_HOME` and `JAVA_HOME`, add the Rust targets (`rustup target add aarch64-linux-android`), then run `npx tauri android init` in `desktop/`. Items 55, 56 and 57 stay [blocked] until then (56 and 57 need Gradle to run their unit tests).

- iOS Wi-Fi Aware (item 58): on a Mac with Xcode (iOS 26 SDK) run `swift test` in `mobile/ios/BloopWifiAware/`, then fill in `SystemRadio.swift` with the WiFiAware framework calls (publish, subscribe, connect, return the peer's link-local address), add the Wi-Fi Aware entitlement and Info.plist service entries, and wire the package into the Tauri iOS project once Android and iOS projects exist. Needs an iPhone 12 or later on iOS 26 for a hand test.

**NEEDS HUMAN: hand tests to run** (note the path chosen and MB/s for each pair)
- [ ] Install `desktop/src-tauri/target/release/bundle/nsis/Bloop_0.1.0_x64-setup.exe` and check the app opens (step 20 changed its startup; the run was not allowed to launch it).
- [x] On eduroam, run the diagnostics (iroh-doctor until C14 exists): UDP out yes or no, public IPv6 yes or no, NAT type, relay latency.
- [x] Repeat on phone mobile data.
- [ ] Repeat on a home Wi-Fi network.
- [ ] Run `run_connection_test(&Targets::public())` on a real network (item 60): check the STUN, n0 relay and Tor authority defaults in `diagnose.rs` answer, and fix any stale host.
- [ ] Transfer eduroam to mobile data.
- [ ] Transfer eduroam to a home network.
- [ ] Transfer eduroam to eduroam, different buildings.
- [ ] Transfer eduroam to eduroam, same room, with Nearby off, then with Nearby on.
- [ ] Nearby: Windows to iPhone, Windows to Android, iPhone to Android.
- [ ] Home relay port mapping (item 47; not tested automatically, since it would open a port on the real router): call `home_relay_start` in the desktop app at home, check that `forwarded` turns true and that the router's port forwarding list shows the TCP port, then `home_relay_stop` and check that the entry is gone.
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

