# Beam connectivity design: account-free, free-forever, any network

Dec 7, 2026 · @L

## Short answer

Beam can run with no Cloudflare, no accounts and no server you pay for, on any network that lets at least web traffic out. One combination stays out of reach: full speed, a hidden IP address and zero third-party machines cannot all hold at once when both people are on networks that block UDP.

Beam tries every path in parallel and keeps the fastest one that works, switching mid-transfer if a faster one opens:

1. **Nearby link**: no network needed. Wi-Fi Aware, Wi-Fi Direct or a hotspot one device creates.
2. **Local network**: mDNS on the same Wi-Fi. Works at home, but eduroam's client isolation usually blocks it.
3. **Direct internet**: iroh QUIC hole punching over IPv6 and IPv4, plus automatic router port mapping.
4. **Home relay**: a Beam desktop that you or a contact leave running on a home network. It relays only for that person's contacts.
5. **n0 public relay**: n0's free iroh relays over HTTPS on port 443. A bonus route, never the only one.
6. **Tor**: a Beam onion service through Arti, with bridges where Tor is blocked. This is also Private mode. Your contact never sees your IP address, no Tor relay sees both your IP address and who you are talking to, and the data stays end-to-end encrypted. Your network can tell you are using Tor unless a bridge is on. Beam tries plain Tor first and switches to a bridge (WebTunnel, then Snowflake) on its own if Tor is blocked. An "Always hide Tor use" setting keeps a bridge on, at the cost of speed.
7. **Capsule**: an encrypted file to carry on a USB stick or send through any app when no live path exists.

Every path carries the same end-to-end encrypted stream, so relays, Tor nodes and campus firewalls only see ciphertext. Contacts find each other through rotating, encrypted records on the BitTorrent Mainline DHT and public Nostr relays, so Beam has no server of its own.

Three trade-offs remain:

- Contacts you mark Trusted get direct paths at full speed, so they can see your IP address. Everyone else gets Private mode (Tor), which hides your IP but is slower.
- When both people can only make outgoing web connections, a third machine must carry the bytes: your home relay, n0's relays or Tor.
- 150 MB/s and faster only happens on Nearby, LAN or direct internet paths. Relay and Tor paths are much slower.

## Requirements check

Six of the eight requirements are fully achievable. Two (hidden IP at full speed, and free relays at any scale) need a trade-off, because they depend on who owns the machine in the middle.

| Requirement | What it physically needs | Verdict | How Beam meets it |
| --- | --- | --- | --- |
| No personal accounts | Discovery and relaying that work without sign-up | Achievable | Mainline DHT, Nostr, n0 public relays and Tor all work with only a keypair |
| 100% end-to-end encrypted | Keys only on the two devices; relays see ciphertext | Achievable | iroh's QUIC (TLS 1.3) between device keys, plus Beam's own file encryption layer on top |
| Works with 2 people | No dependence on other Beam users being online | Achievable | Every path works with just the two devices; home relays are optional |
| Works with 2 million people | Discovery and relaying that do not cost Beam more per user | Partly | Direct, Nearby, DHT and Nostr scale for free. Relayed bytes are the one cost that grows with users |
| Free forever | Nobody sends Beam a bill | Achievable for connections | No Beam servers exist. App store distribution is the exception (see Risks) |
| Any network, including eduroam | A path that survives UDP blocking and client isolation | Achievable | Relay over TCP 443 or Tor with bridges, plus the Nearby link on the same campus |
| No network at all | A radio link between the two devices | Achievable in person | Wi-Fi Aware, Wi-Fi Direct, a hotspot, or a Capsule file |
| Never expose IP addresses | Someone else's machine between the two devices | Trade-off | Hidden from the public always; hidden from your contact only in Private mode (Tor), which is slower |

The physics behind the two trade-offs is simple. Two devices that can only open outgoing web connections cannot reach each other: some third machine must accept both connections. Without an account, that machine belongs to n0, the Tor volunteer network, or you.

## How eduroam and other hard networks behave

Eduroam has no single firewall policy: each campus sets its own, and the only thing every campus must allow is ordinary web traffic. Beam therefore has to assume the worst case (outgoing TCP 443 only) and treat everything better as a speed bonus.

The UK eduroam technical guidance lists a minimum set of protocols for visitors, mostly web, email and VPN, and says all other protocols may be blocked ([Jisc](https://community-stg.jisc.ac.uk/printpdf/834)). Port lists from US campuses such as Texas State only name TCP 443 for HTTPS and a few VPN ports, with no word on general UDP ([Texas State](https://services.txst.edu/TDClient/39/ITAC/KB/Article/419/eduroam-Port-Restrictions)).

| Behaviour seen on eduroam | Effect on Beam | Beam's answer |
| --- | --- | --- |
| Client isolation: devices on the same eduroam cannot reach each other | LAN discovery and same-campus direct links fail (PairDrop fails for this reason) | Nearby link for the same room; relay or Tor for the same campus |
| Most or all UDP blocked on some campuses: one user found UDP 443, 51820, 1194 and 4500 all failed while SSH over TCP worked ([OpenWrt forum](https://forum.openwrt.org/t/wireguard-and-eduroam/184337)) | No QUIC hole punching and no Mainline DHT from that network | Relay over HTTPS on TCP 443; Nostr over WebSockets for discovery |
| QUIC deliberately blocked: Palo Alto's best-practice policy blocks QUIC on UDP 80 and 443 so the firewall can inspect traffic ([Palo Alto](https://docs.paloaltonetworks.com/best-practices/internet-gateway-best-practices/best-practice-internet-gateway-security-policy/define-the-initial-internet-gateway-security-policy/step-3-create-the-application-block-rules)) | Never send Beam's direct traffic on UDP 443 hoping to blend in | Random high UDP ports for direct; TCP 443 for relays |
| Fixed ports blocked: a P2P app found eduroam blocked its port 56000 while home NAT worked ([developer forum post](https://delibera.ethosfera.org/hm/z6Mko5npVz4Bx9Rf4vkRUf2swvb568SDbhLwStaha3HzgrLS/community/eduroam-p2p-connectivity-issue)) | Any design built on one fixed port breaks | No fixed ports anywhere in Beam |
| Large campus NATs often change the outside port per destination ("hard NAT") | Classic hole punching fails | iroh 1.0 can now punch when either side is behind a hard NAT, as long as the other is not ([iroh 1.0 rc.1](https://iroh.computer/blog/iroh-1-0-0-rc-1)) |
| Many campuses hand out public IPv6 addresses | No NAT on IPv6, only a stateful firewall, which simultaneous hole punching usually passes | Always try IPv6 first; verify on your campus in the hand tests |
| Outgoing TCP 443 always works | Something always gets through | Every fallback path ends on TCP 443 |

The same picture covers hotel Wi-Fi, corporate guest networks and most mobile carriers. Mobile data usually allows UDP but sits behind carrier NAT, so Beam treats it as "hole punch first, relay second".

## Options researched

iroh stays the core, but its defaults change: Beam turns off n0's DNS discovery, adds Mainline DHT, Nostr, a home relay and Tor, and treats n0's public relays as one fallback among several.

| Option | What the research found | Verdict |
| --- | --- | --- |
| [iroh 1.0](https://iroh.computer/blog/v1) (Rust) | Stable since June 2026 with a frozen wire protocol. n0 says about 95% of a connection's data normally flows directly between devices | **Core transport** |
| [n0 public relays](https://docs.iroh.computer/relays/rate-limiting) | Free, no account. Limits are unpublished, per connection, and can change; n0 calls them development and hobby infrastructure | **Fallback only** |
| [n0 Shared relays](https://docs.iroh.computer/iroh-services/relays/shared) | Account plus Pro plan; 5 MB/s limit, 100 GB a month then $0.09/GB | Rejected: account and cost |
| Cloudflare Workers relay | Needs a Cloudflare account | Rejected: account |
| Self-hosted iroh-relay | Open source; rate limiting is off by default on your own relay | **Home relay**, embedded in the desktop app |
| [Mainline DHT](https://docs.iroh.computer/connecting/dht-address-lookup) via pkarr | About 10 million BitTorrent nodes, no server. Records are signed, under 1,000 bytes and expire after hours, so they are republished. UDP only | **Primary discovery**, with encrypted records |
| n0 DNS discovery (dns.iroh.link) | On by default. Publishes each device's addresses under its public key on an n0 server | **Off**: anyone holding a key could look up the IP |
| Nostr relays via WebSockets | Hundreds of public relays, identity is a keypair, runs over TCP 443 | **Discovery fallback** when UDP is blocked |
| [Tor via Arti](https://blog.torproject.org/arti_1_7_0_released/) | Rust Tor; onion-service restricted discovery is stable, congestion control is on by default since Arti 2.5.0, and bridges work through external obfs4, Snowflake or WebTunnel binaries | **Last resort and Private mode** |
| libp2p DCUtR | Largest real-world study: 70% ± 7.1% hole-punch success from 4.4 million attempts ([Trautwein et al.](https://arxiv.org/abs/2604.12484)) | Not chosen; iroh covers the same ground, and libp2p's free relays only carry signalling |
| WebRTC with [Trystero](https://github.com/dmotz/trystero) | Browser peers find each other over Nostr or BitTorrent trackers with no account; the data then flows directly and encrypted | **Browser direct path** |
| Free TURN ([Open Relay](https://www.metered.ca/tools/openrelay/)) | Now needs a Metered sign-up; 20 GB a month free | Rejected: account |
| [Wi-Fi Aware](https://www.macrumors.com/2025/06/21/ios-26-adding-two-new-wi-fi-features/) | iOS 26 opened it to all apps worldwide on iPhone 12 and later. macOS does not have it, and iPhone-to-Android pairing is still patchy | **Nearby link on phones** |
| [Windows Wi-Fi Direct legacy mode](https://learn.microsoft.com/en-us/windows-hardware/drivers/partnerapps/wi-fi-direct) | An app can start its own access point with a chosen name and password that any device can join | **Nearby link on Windows** |
| Magic Wormhole-style pairing | A short code run through SPAKE2 ([RFC 9382](https://www.rfc-editor.org/rfc/rfc9382.html)) yields a strong shared key, even over relays you do not trust | **Pairing** |

## Recommended architecture: the path ladder

Beam never makes the user choose a route: a path racer starts every route it can at once, keeps the fastest that works, and moves the transfer to a faster route the moment one opens.

&#91;embedded content: Beam path ladder · 3 ways to find a contact, 7 paths, one encrypted stream\]

The racer feeds all seven paths; the top paths are fastest, the lower ones get through harder networks. A transfer runs in four steps:

1. **Find.** Beam looks the contact up on the Mainline DHT and Nostr at the same time, and on the local network with mDNS. A Nearby QR code skips this step.
2. **Connect.** iroh first reaches the contact through the best relay it can get (home relay, then n0), then hole punches a direct path over IPv6 and IPv4 with the relay's help.
3. **Widen.** If no direct path appears within a few seconds, Beam also starts Tor in parallel, so a fallback is already warm if the relays are slow or blocked.
4. **Upgrade.** When a faster path opens mid-transfer, the remaining chunks move to it. Each chunk is checked on its own, so switching never corrupts the file.

**Private mode** skips everything except Tor, for discovery as well as data. It is the only mode where your contact never learns your IP address.

**Trust levels decide the mode.** Every new contact starts as Untrusted, and all transfers with them run in Private mode, so they never learn your IP address. One tap marks a contact Trusted; after you have exchanged many transfers or messages with someone over time, Beam suggests trusting them but never switches on its own. Trusted contacts get the whole path ladder at full speed. Removing trust switches back to Private mode at once.

Two details keep this airtight. Beam publishes rendezvous records with real IP addresses only for Trusted contacts; Untrusted contacts only ever receive an onion address. Nearby links work for both, because a direct Wi-Fi link reveals no internet address.

The app shows the current route in plain words (Nearby, Direct, Relay, Tor or Slow route), so users understand the speed without any networking knowledge.

## Encryption, identity and pairing

Beam encrypts twice: once in the connection and once on the file itself, so no relay, Tor node, campus firewall or lost USB stick ever holds readable data. Keys never leave the two devices, and nothing is registered anywhere.

**Identity.** Each install creates a long-term Ed25519 identity key, kept in the operating system's key store (Windows Credential Manager, Keychain, Android Keystore). This key is who you are to your contacts. The iroh endpoint key used on the network is separate and is replaced regularly, so relays cannot link your sessions over time.

**Pairing, once per contact.** Two ways, both ending in a 256-bit pair secret:

1. **In person**: scan a QR code holding the other device's identity key and a one-time secret.
2. **At a distance**: one person reads out or texts a short code such as `7-purple-lantern`. Both devices run SPAKE2 with it over a Nostr relay or iroh relay. A wrong guess fails, and the relay learns nothing it could brute-force later.

Both screens then show the same 6-digit safety number, computed from both identity keys. Matching numbers prove there is no one in the middle. (Built as 5,200 rounds of SHA-512 over both keys, as Signal does, so it stays the same for a pair. Six digits are 20 bits: it is a second check behind SPAKE2 or the QR code, which a man in the middle must beat first, during the pairing.)

**What the pair secret drives (via HKDF):**

- Rotating rendezvous keys, a new pair per day and per direction, so contacts can find each other on the DHT and Nostr without a fixed public address.
- The key that encrypts those rendezvous records, so only your contact can read your current addresses. Every sealed record is padded to the same size (888 bytes), so its length does not show whether it holds IP addresses (Trusted) or only an onion address, and it is bound to its day and slot so a copy elsewhere does not open.
- Mutual authentication inside every connection: each side signs a fresh challenge with its identity key. The signed text is tied to the pair secret and to bytes exported from that connection's TLS session, so a proof relayed into another connection fails.

**Connection layer.** iroh runs QUIC over TLS 1.3 between endpoint keys, and relays only forward ciphertext ([iroh FAQ](https://www.iroh.computer/docs/faq)). Beam builds iroh with the aws-lc-rs crypto provider and rustls' prefer-post-quantum option, which turns on the hybrid X25519MLKEM768 key exchange ([iroh post-quantum guide](https://iroh.computer/blog/iroh-post-quantum-handshakes)). Each session gets fresh keys, so a stolen device key does not unlock past transfers.

**File layer.** Every transfer gets a random file key. Files are cut into 1 MiB chunks, each sealed with AES-256-GCM (or XChaCha20-Poly1305 where the CPU lacks AES instructions) and checked against a BLAKE3 hash. File names, sizes and folder layout travel inside an encrypted manifest. This layer lets an interrupted transfer resume on a different path, and it is what protects a Capsule. Files are also cut into 16 MiB parts, each sealed with its own end check, so one transfer can run over up to four connections to the same contact at once: one QUIC connection tops out at about 150 MB/s on a fast PC (packet handling), four share the work.

**Speed check.** Two encryption layers cost CPU time. Modern laptop CPUs seal AES-GCM much faster than 1 GB/s per core, but the build plan includes a benchmark gate so the second layer can never become the bottleneck.

## No-network and same-room mode

When two people are in the same room, Beam stops using the building's network and makes its own Wi-Fi link between the two devices. This is the only fast path for two students on the same eduroam, because client isolation blocks them from reaching each other.

The user taps **Nearby**. One device creates the link and shows a QR code holding the link's name, password and a one-time pairing secret; the other scans it and joins. iroh then connects directly over that link, with the same encryption as everywhere else.

| Devices | How the Nearby link is made | Notes |
| --- | --- | --- |
| Windows with anything | Beam starts its own access point through Wi-Fi Direct legacy mode, with a chosen name and password ([Microsoft](https://learn.microsoft.com/en-us/windows-hardware/drivers/partnerapps/wi-fi-direct)) | Cannot run while Windows Mobile Hotspot is on. The joining device leaves eduroam during the transfer |
| iPhone with iPhone or iPad | Wi-Fi Aware, iOS 26 and later, iPhone 12 and later | No access point or internet needed ([MacRumors](https://www.macrumors.com/2025/06/21/ios-26-adding-two-new-wi-fi-features/)) |
| iPhone with Android | Wi-Fi Aware first; if pairing fails, Android starts a local-only hotspot and the iPhone joins it | Developers report iPhone-to-Android Wi-Fi Aware only works on some Android models ([Apple forums](https://developer.apple.com/forums/thread/790195)) |
| Android with Android | Wi-Fi Aware, else Wi-Fi Direct | Built into Android for years |
| Mac with anything | The Mac joins the other device's access point or hotspot | macOS 26 has no Wi-Fi Aware ([Apple forums](https://developer.apple.com/forums/thread/787701)) |
| Two laptops with a cable | Ethernet or a USB4/Thunderbolt cable makes a tiny private network that mDNS finds | The fastest path. USB4/Thunderbolt or 2.5 GbE can pass 150 MB/s; plain gigabit Ethernet tops out near 117 MB/s |
| Nothing works | **Capsule**: an encrypted .beam file carried on a USB stick or sent through any app | Readable only by the paired contact |

Wireless Nearby links run at Wi-Fi speed, which depends on the chips and distance; expect less than a cable. The joining device usually loses its internet connection while the link is up, so Beam reconnects to eduroam automatically when the transfer ends.

## Browser and phone version

The phone apps get every path the desktop has; the browser version is a lighter fallback for people who have not installed Beam, because a web page cannot hole punch, run Tor or make a Nearby link.

**Phone apps (Tauri mobile).** iroh, the DHT client, Nostr and Arti are all Rust libraries, so they compile into the same app as on desktop. Wi-Fi Aware and the hotspot fallback need small native plugins: Swift on iOS, Kotlin on Android. Phones should hand transfers to the operating system's background-transfer rules so a locked screen does not kill a long transfer.

**Browser version.** Browsers cannot send UDP packets to arbitrary addresses, so iroh compiled for the web is relay-only, though still end-to-end encrypted ([iroh docs](https://docs.iroh.computer/deployment/wasm-browser-support)). Beam's browser client therefore uses two paths:

1. **WebRTC direct**: peers find each other through public Nostr relays or BitTorrent WebSocket trackers, as [Trystero](https://github.com/dmotz/trystero) does, with no account. The desktop app answers through the experimental [iroh-webrtc-transport](https://docs.rs/iroh-webrtc-transport) crate or a plain Rust WebRTC library.
2. **iroh relay over WebSockets**: when WebRTC fails (no free TURN server exists without sign-up), the browser reaches the other side through the home relay or an n0 public relay.

Beam's file layer runs in the browser too, so the browser path keeps the same double encryption. Expect it to be slower than the native app.

**LAN Boost (a browser on a phone, H5).** When a phone has only a browser and the route is a slow relay, the desktop app makes its Nearby network (the Wi-Fi Direct access point above) and serves a small page on it over plain HTTP. It listens only on the access point's address, plus the shared Wi-Fi's in case that network lets devices see each other. The person scans two codes on the phone: one to join the network, one to open `http://<address>:<port>/#<secret>`. The 128-bit secret stays in the fragment, which browsers never send. From it the page derives the API token and a file-layer key per transfer with HKDF-SHA256 in plain JS. A plain `http://` page has no `crypto.subtle`, and Safari refuses self-signed certificates, so the page uses no TLS. Every frame is sealed with the file layer's WebAssembly (XChaCha20-Poly1305), so the network only sees sizes. Uploads go as parallel requests of sealed 1 MiB frames, because Safari can't stream a request body. Downloads come as one stream of sealed frames per file, a few files at once. Weak spot: someone who controls the access point's network could swap the page itself (no TLS). Only the phone has that network's one-time password, and the session ends when Boost stops.

**Hosting the web page.** Every web host needs an account of some kind. To stay account-free, the browser client should ship as a single self-contained HTML file that people can open from a download or a USB stick, with an optional mirror on IPFS public gateways.

## Scaling from 2 users to 2 million

Everything in Beam scales for free except relayed bytes. Two people and two million people cost Beam the same (nothing) as long as most transfers go direct; the risk at scale is speed on relayed transfers, not a bill.

| Part | 2 users | 2 million users | Who carries it |
| --- | --- | --- | --- |
| Nearby, LAN and direct internet | Free | Free | The two devices |
| Discovery on Mainline DHT | A few small records | Millions of 1 KB records, republished every few hours; small next to BitTorrent's own traffic on a network of about 10 million nodes ([pkarr](https://github.com/Pubky/pkarr)) | BitTorrent DHT nodes worldwide |
| Discovery on Nostr | A few messages | Spread across many public relays; only used when the DHT is unreachable | Public Nostr relay operators |
| Home relays | Optional | Capacity grows with users, because each person's home desktop serves only their own contacts | The person who runs it |
| n0 public relays | Fine | Shared limits across every iroh app, so speed drops as load grows | n0, at its discretion |
| Tor | Fine | Bulk transfers from many users share capacity with people who rely on Tor for safety | Tor volunteers |

The audience makes the relay share the key number. iroh's 95% direct figure comes from typical networks; a student audience on UDP-blocked eduroam will relay far more often. Beam should measure its own direct-versus-relayed share (locally, with no telemetry) from the hand tests before anyone promises speeds.

If Beam grows large and relayed speed becomes the complaint, there are three choices, none needed now: accept slower relayed transfers, encourage home relays, or have someone fund a Beam relay. The last one needs an account and money, so it stays a future decision.

## Risks and honest limits

The connection design has no single point of failure, but two things can still cost money or need an account: putting the app on iPhones, and hosting the download. Everything else in this table is a speed or privacy trade-off, not a blocker.

| Risk | Impact | Mitigation |
| --- | --- | --- |
| n0's public relays are rate-limited, unguaranteed and "for development and hobby use"; limits can change at any time ([iroh docs](https://docs.iroh.computer/relays/rate-limiting)) | Relayed transfers slow down or stop working | Never the only relay: home relay first, Tor last. Beam keeps working if n0 disappears |
| Both people on UDP-blocked networks with no home relay | Only n0 relays or Tor remain | Shown honestly in the app as "Slow route"; suggest Nearby if they are in the same place |
| IP addresses on direct paths | Your contact sees your IP | Private mode sends discovery and data through Tor; Beam never publishes IPs in readable form |
| Relays, DHT nodes and Nostr relays see the IP that connects to them | They learn that someone used Beam, not who you talk to | Rotating rendezvous keys and encrypted records; Private mode hides even that |
| Campus rules on Tor bridges and circumvention | A school may treat it as a policy breach | Tor is a fallback the user can switch off; normal paths look like ordinary HTTPS |
| iPhone distribution: the App Store needs the Apple Developer Program at $99 a year; a free Apple ID install expires after 7 days ([Apple](https://developer.apple.com/support/compare-memberships)) | "Free forever" breaks for iPhone users | Ask whether your university is in Apple's iOS Developer University Program, whose memberships do not expire ([Apple](https://developer-mdn.apple.com/support/renewal/)) |
| Hosting downloads and the web client needs some host account | A personal account becomes linked to Beam | Ship the single-file web client; decide later where installers live |
| Unsigned Windows installers | Windows shows a warning before installing | Acceptable for now; code signing costs money |
| iPhone-to-Android Wi-Fi Aware works only on some Android models; macOS has none | Nearby falls back to a hotspot | Automatic fallback, plus the QR join flow |
| Tor bridges need extra helper programs (obfs4/lyrebird, Snowflake, WebTunnel) shipped with the app ([Arti docs](https://arti.torproject.org/censorship/pluggable-transports)) | Bigger installer, more to maintain | Bundle them only on desktop at first |
| Both people behind hard NATs | iroh does not claim to punch this case | Relay or Tor; the hand tests measure how often it happens on your campus |

## Build plan for the overnight Claude Code loop

Fourteen connectivity items, each small enough for one loop run and each with a test that runs on your Windows machine without a real hostile network. They replace the Cloudflare relay items in PROGRESS.md; real-network behaviour is checked by the hand tests in the next section.

1. **C1 iroh 1.x base.** Upgrade to iroh 1.x with the aws-lc-rs provider, prefer-post-quantum, IPv6 and the port mapper on. *Done when* two endpoints connect over loopback and the log shows the X25519MLKEM768 key exchange.
2. **C2 Turn off public address records.** Stop publishing direct addresses to n0's DNS server. *Done when* a test confirms no publish request is sent.
3. **C3 Identity and pairing.** Identity key in the OS key store; QR pairing; short-code pairing with SPAKE2; 6-digit safety number. *Done when* two in-process devices pair through a mock relay, a wrong code fails, and both safety numbers match.
4. **C4 Private DHT rendezvous.** Daily, per-direction keys derived from the pair secret; encrypted records on Mainline DHT through a custom iroh address lookup. *Done when* a contact's record resolves on a local test DHT and an outsider without the pair secret cannot read or find it.
5. **C5 Nostr rendezvous fallback.** The same encrypted record sent as a short-lived Nostr event over WebSockets, to several public relays. *Done when* resolution works against a local test relay with UDP disabled.
6. **C6 File layer.** 1 MiB chunks, AES-256-GCM (XChaCha20-Poly1305 fallback), BLAKE3 checks, encrypted manifest, resume from any chunk. *Done when* round-trip and tamper tests pass and the seal benchmark beats 300 MB/s per core (twice the 150 MB/s goal).
7. **C7 Path racer, trust levels and status.** Start all paths at once, keep the best, upgrade mid-transfer; show Nearby, Direct, Relay, Tor or Slow route in the UI. Untrusted contacts get only Tor and Nearby; Trusted contacts get every path. Add a Trust button on each contact and a trust suggestion after repeated exchanges. *Done when* a simulated transfer moves from relay to direct without restarting.
8. **C8 Home relay spike.** Find out how iroh 1.x's relay client can trust the home relay: a free Let's Encrypt IP-address certificate (six-day lifetime, renewed automatically) or a certificate pinned at pairing. *Done when* a short written finding is in PROGRESS.md.
9. **C9 Home relay.** Embed iroh-relay in the desktop app, off by default, port-mapped, serving only the owner's contacts. *Done when* two endpoints with UDP disabled transfer a file through it on loopback.
10. **C10 Tor path.** arti-client with an onion service (restricted discovery) for Private mode and as the last fallback; automatic switch to a WebTunnel or Snowflake bridge when plain Tor is blocked; an "Always hide Tor use" setting. *Done when* an in-app test connects to its own onion service and transfers 10 MB.
11. **C11 Nearby on Windows.** Wi-Fi Direct legacy access point with a QR join code. *Done when* the access point starts and stops cleanly from the app; the cross-device run is a hand test.
12. **C12 Nearby on phones.** Wi-Fi Aware plugins for iOS and Android, plus the Android local-only hotspot fallback. *Done when* the plugins build and their unit tests pass; device runs are hand tests.
13. **C13 Capsule.** Export a transfer as one encrypted .beam file for a paired contact, and import it. *Done when* a round trip works and any other key fails.
14. **C14 Diagnostics screen.** A built-in connection test that reports UDP, IPv6, NAT type, relay reachability and Tor reachability, and stores results locally only. *Done when* it runs on loopback and produces a shareable text report.

Suggested order for three items per run: C1 to C3, then C4 to C6, then C7 to C9, then C10 to C12, then C13 and C14.

## Hand tests to run

The first test decides how much of this design matters on your campus: whether eduroam lets UDP out. Run it before the loop builds C4 onward, then work down the list as features land. For each pair, note the path Beam chose and the speed in MB/s.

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

### Results so far (iroh-doctor, 2026-12-07)

| Network | UDP v4 | IPv6 | NAT | Nearest n0 relay |
| --- | --- | --- | --- | --- |
| eduroam | yes | no | hard (mapping varies by destination) | use1, ~23 ms |
| Phone hotspot (mobile data) | yes | no | easy | use1, ~49 ms |

Expected, not yet tried with a transfer: eduroam to an easy-NAT network hole punches directly (iroh 1.0, hard + easy); eduroam to eduroam needs relay or Tor; the same campus uses Nearby. No design change.

These results are for one campus only. No path or fallback is removed, simplified or moved down because of them. Beam must still work automatically with UDP fully blocked, only TCP 443 open, Tor blocked or no network at all (relays over 443, Tor bridges, Nearby, Capsule), and each fallback has a test that simulates that network and proves the transfer completes.

## Sources

- [iroh 1.0 announcement and public relay policy](https://iroh.computer/blog/v1)
- [iroh 1.0.0-rc.1: hard-NAT hole punching](https://iroh.computer/blog/iroh-1-0-0-rc-1)
- [iroh relay rate limiting](https://docs.iroh.computer/relays/rate-limiting)
- [iroh Shared relays pricing](https://docs.iroh.computer/iroh-services/relays/shared)
- [iroh DHT address lookup](https://docs.iroh.computer/connecting/dht-address-lookup)
- [iroh in the browser](https://docs.iroh.computer/deployment/wasm-browser-support)
- [iroh post-quantum handshakes](https://iroh.computer/blog/iroh-post-quantum-handshakes)
- [iroh port mapper (UPnP, PCP, NAT-PMP)](https://docs.rs/crate/iroh/1.0.0/source/src/portmapper.rs)
- [pkarr and the Mainline DHT](https://github.com/Pubky/pkarr)
- [Trautwein et al., large-scale NAT traversal measurement (IMC '26)](https://arxiv.org/abs/2604.12484)
- [Jisc eduroam guidance on visitor protocols](https://community-stg.jisc.ac.uk/printpdf/834)
- [Texas State eduroam port list](https://services.txst.edu/TDClient/39/ITAC/KB/Article/419/eduroam-Port-Restrictions)
- [OpenWrt forum: UDP blocked on eduroam](https://forum.openwrt.org/t/wireguard-and-eduroam/184337)
- [Palo Alto best practice: block QUIC](https://docs.paloaltonetworks.com/best-practices/internet-gateway-best-practices/best-practice-internet-gateway-security-policy/define-the-initial-internet-gateway-security-policy/step-3-create-the-application-block-rules)
- [Tailscale: NAT traversal and DERP over TCP 443](https://tailscale.com/blog/nat-traversal-improvements-pt-1)
- [Arti 1.7.0: onion service restricted discovery](https://blog.torproject.org/arti_1_7_0_released/)
- [Arti 2.5.0: congestion control on by default](https://forum.torproject.org/t/arti-2-5-0-released-stable-counter-galois-onion/21809)
- [Arti pluggable transports](https://arti.torproject.org/censorship/pluggable-transports)
- [Trystero serverless WebRTC](https://github.com/dmotz/trystero)
- [Metered Open Relay TURN](https://www.metered.ca/tools/openrelay/)
- [iOS 26 Wi-Fi Aware](https://www.macrumors.com/2025/06/21/ios-26-adding-two-new-wi-fi-features/)
- [Apple forums: Wi-Fi Aware between iOS and Android](https://developer.apple.com/forums/thread/790195)
- [Apple forums: no Wi-Fi Aware on macOS 26](https://developer.apple.com/forums/thread/787701)
- [Microsoft: Wi-Fi Direct legacy access point](https://learn.microsoft.com/en-us/windows-hardware/drivers/partnerapps/wi-fi-direct)
- [SPAKE2, RFC 9382](https://www.rfc-editor.org/rfc/rfc9382.html)
- [Let's Encrypt IP address certificates](https://letsencrypt.org/2026/01/15/6day-and-ip-general-availability.html)
- [Apple Developer membership comparison](https://developer.apple.com/support/compare-memberships)

## Verification notes (checked Dec 7, 2026)

Checked against crates.io, npm, the published crate sources and the projects' docs. The decisions above are unchanged; items marked **Owner** are listed under NEEDS HUMAN in `PROGRESS.md`.

**Versions now:** iroh and iroh-relay 1.6.0 (Rust 1.91+), iroh-mainline-address-lookup 0.6.1, iroh-mdns-address-lookup 0.6.1, pkarr 9.0.0, mainline 8.0.1, arti-client 0.49.0 (Rust 1.92+), nostr 0.45.10, nostr-sdk 0.45.7 (both pre-1.0), spake2 0.4 stable (0.5.0-pre.0 is a pre-release), Trystero 0.27.0, iroh-doctor 0.101.0, iroh-webrtc-transport 0.1.0-alpha.2.

**Differences from the text above**

- **Arti restricted discovery is behind an experimental feature** (`restricted-discovery`, marked `__is_experimental`, not part of `full`), not stable. **Owner**
- **n0 DNS does not publish IP addresses by default.** The publisher and the Mainline lookup both default to relay URL only. Turning n0 DNS off still stands: the record ties a key to a relay. Beam's own records must opt in to direct addresses.
- **`prefer-post-quantum` is a rustls feature, not an iroh one.** iroh needs `default-features = false` with `tls-aws-lc-rs`: if ring is also on, ring wins and there is no post-quantum exchange. Dropping defaults also drops `portmapper` and `metrics`, so re-add what is wanted.
- **`presets::Minimal` leaves relays disabled**, so C2 must set the relay mode itself.
- **Custom lookup** is the `AddressLookup` trait, added with `Builder::address_lookup`. Mainline records from the stock crate are signed, not encrypted, so C4 needs its own implementation, as planned. (Built 2026-12-08 as `net/src/lookup.rs` and `board.rs`, now also reading Nostr, on the `mainline` crate directly: the sealed 888-byte record is the BEP 44 value, so no pkarr DNS packet. iroh's `resolve` is keyed by endpoint id, which changes daily, so the app first calls `find(contact)`; `resolve` then answers only for endpoint ids learned that way.)
- **iroh's mDNS lookup announces in the clear** (found 2026-12-08, item 30): the endpoint id is the instance name, and the addresses, first relay URL and user data go in the records, heard by everyone on the network; a TXT attribute, once set, is never taken back. So `net/src/local.rs` announces only while the device has a Trusted contact (otherwise it only listens, under a throwaway id), sends only private, link-local and loopback addresses (no public address, no relay), and carries one 8-byte tag per Trusted contact in the user data (HKDF of the pair secret, bound to the day and the endpoint id, at most 16), so only those contacts can tell the announcement is theirs. Stopping restarts mDNS rather than editing what was announced.
- **iroh is not in the project yet**, so C1 adds it rather than upgrades it.
- **SPAKE2:** the `spake2` crate Beam already uses is not RFC 9382 wire-compatible and has no formal audit. Only Beam talks to Beam, so C3 keeps it. `pakery-spake2` 0.6.2 claims the RFC test vectors but is young. **Owner**
- **Trystero** is JavaScript only (browser, Node, Bun, Deno): no Rust peer. It encrypts SDP, but connects before Beam's PAKE could run, so Beam writes its own small signaling over the same public relays.
- **Browsers cannot trust a pinned certificate.** A home relay with a certificate pinned at pairing would work for apps only; the browser needs the Let's Encrypt IP certificate. (C8 answered 2026-12-09, item 46 in PROGRESS.md: apps pin, proven in `net/tests/relay_pin.rs`; IPv6 address relay URLs fail in iroh 1.6; iroh-relay's own Let's Encrypt mode cannot ask for an IP certificate; and every such certificate puts the home IP address in the public Certificate Transparency logs. **Owner**)
- **Arti pluggable transports** are external programs. Its docs show obfs4 and Snowflake; WebTunnel is not named there, so C10 must prove it.

**Matches:** aws-lc-rs provider and `X25519MLKEM768`; browsers are relay-only; n0 relays are free, rate-limited per connection, limits unpublished, for development and hobby use; relay certificate trust is configurable (`ca_tls_config`).

**Not checked:** the hard-NAT claim, Arti congestion control defaults, the Wi-Fi Aware and Wi-Fi Direct claims, the eduroam sources.

**Conflicts with the rest of the project**

- The browser cannot run Tor or Nearby, and every new contact is Untrusted, so under the trust rules a browser could not connect to a new contact at all. **Owner**
- The 12 MB installer budget is unlikely to hold with iroh, Arti, the relay server and bridge programs. **Owner**
- "Users choose nothing except Trust and Private mode" against this design's "Always hide Tor use" setting and the optional home relay. **Owner**
- No C item builds the phone app that C12's plugins live in, and iOS cannot be built on Windows. **Owner**
