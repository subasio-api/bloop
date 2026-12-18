# Connectivity audit and release acceptance

## Findings and changes

| Before | Change |
|---|---|
| Saved peers appeared Away whenever multicast discovery was absent, even if the internet transport was working. | Probe saved and discovered identities over authenticated QUIC; distinguish checking, reachable, and not reachable. The presence ALPN is separate from file offers, with the existing transfer ALPN negotiated for older endpoints. |
| Device codes discarded relay hints and public direct addresses. | Serialize a bounded set of direct IPs and approved default relay URLs. Keep legacy identity and address codes readable. Wait briefly for the local relay before copying a code or sharing a ticket. |
| Queued attempts could reuse stale hints after a Wi-Fi move and had no contextual error. | Alternate saved hints with fresh configured address lookup; retain local multicast routes, expose retry state and first selected route. |
| A multicast service construction error could prevent all native networking. | Continue with the IP/relay endpoint when local discovery setup fails. UI distinguishes local discovery listening from verified reachability. |
| Hidden startup depended on the WebView. | Start the native receiver at application setup; UI init is guarded and retryable. |
| A malformed queued job could block every subsequent connection at startup. | Validate stored share structure, restore independent jobs, preserve malformed job files and show a warning. |
| A copied phone URL could select an unsuitable adapter. | Enumerate private adapters, default to a preferred candidate, and allow explicit adapter selection before sharing. Browser sharing is still unencrypted, explicitly local only. |
| Existing tickets could not be reopened in the UI. | Reissue current addresses for an active ticket without changing its capability. |
| Network badge silently toggled offline-only transport. | Open a connection panel with relay status, mode, peer counts, recheck and sanitized copyable diagnostics. Make cross-network pairing an obvious first action and confirm device safety ID before manual save. |

## Architecture and research

- Bloop keeps its existing end-to-end authenticated Iroh QUIC file protocol, stable device identities, local source files, verified chunks and final file verification. The relay forwards encrypted packets rather than storing transfers. The N0 preset supplies public relays and DNS/HTTPS address lookup; explicit relay hints reduce dependence on lookup, and refreshed lookup handles changing routes. See [Iroh address lookup](https://docs.rs/iroh/1.7.0/iroh/address_lookup/index.html), [relay and direct path design](https://www.iroh.computer/blog/iroh-on-QUIC-multipath), and [public relay service limits](https://www.iroh.computer/blog/v1).
- AirDrop demonstrates a useful interaction model: choose a visible recipient, accept or decline, and maintain an active transfer after leaving nearby range when possible. See [Apple's AirDrop guide](https://support.apple.com/guide/iphone/use-airdrop-to-send-items-iphcd8b9f0af/ios). Bloop uses a distinct IP-based architecture, interface, and identity model.
- Nearby means multicast on a reachable IP network. It is not Bluetooth-based discovery or Wi-Fi Direct. Enterprise networks may suppress multicast or isolate clients; the internet relay path is then necessary. Actual eduroam policy varies by institution. Do not infer isolation just from a missing peer. If both direct reachability and the relay are blocked, Bloop must queue/retry or ask the user to switch networks.
- Public relays are shared, rate limited, and not a Bloop-operated availability guarantee. For production-grade service, operate and monitor an appropriately provisioned relay and authenticated address lookup service (including regional coverage, health checks, security updates and abuse controls). This audit did not provision external infrastructure, change trust policy, or deploy a public service.
- A device code is public addressing information, not a file capability. Compare the full displayed safety ID on an independent channel. A transfer ticket is a private capability; do not publish it. Trust remains opt-in per full public key.

## Test matrix on two physical computers

Test current builds on **both** systems, not just one. Keep Bloop running on both, verify their IDs and save each other. Use a small text file first, then a large binary file and a nested folder. Compare BLAKE3 or SHA-256 hashes of sent and received files.

| Scenario | Setup | Acceptance criteria |
|---|---|---|
| Same private Wi-Fi | Automatic mode on both | Both discovered or paired by code; Reachable; transfer accepted and verified; route may start relayed and switch direct. |
| Offline LAN | Disconnect router WAN; Direct only on both | No relay connection; local discovery or manual direct code; push/pull transfer verifies. |
| Different Wi-Fi | Mac on home Wi-Fi, PC on mobile hotspot | Automatic mode; relay connected on both; exchange fresh device codes; reachability and bidirectional send without local discovery. |
| Eduroam | Both on campus Wi-Fi, then campus + hotspot | Automatic mode; relay status visible, verify code pairing, push and pull; if direct blocked, relay may carry data. If relay unavailable, capture diagnostics rather than claim success. |
| Network change | Switch one machine between Wi-Fi networks during a transfer | Job reconnects and reuses verified chunks; final file hash matches. A saved identity remains the same. |
| Sleep / exit / relaunch | Queue to receiver while stopped; relaunch in tray | No false success while unavailable; job retries automatically and receiver sees the request or trusted auto-accept. |
| Approvals | Untrusted sender, decline; then accept another | No files published before approval; decline is terminal; trust is explicitly opt-in. |
| Ticket | Share, close ticket dialog, reopen through active transfer; copy to receiver | Current ticket works, only one successful claim, expired/completed ticket is rejected. |
| Phone | Private Wi-Fi/hotspot with multiple computer adapters | Choose correct adapter; browser loads; upload/download verifies; Stop revokes session. Never use cleartext browser access for sensitive files. |
| Compatibility | Legacy code and current code on updated builds | Legacy code parses, current code retains relay. Older clients may reject new relay-bearing codes; use a ticket or upgrade. |

### Commands

```sh
npm run build
cargo fmt --all --check
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --no-fail-fast
cargo test -p transfer-core --test transfer internet_relay_hint_round_trip -- --ignored --nocapture
```

For a standalone CLI check (CLI identity differs from desktop):

```sh
bloop doctor
bloop doctor 'OTHER_DEVICE_CODE'
bloop --offline doctor 'OTHER_DEVICE_CODE'
```

In the desktop app use the header connection badge → Check connections. Copy diagnostics includes only version, platform, mode, relay state and anonymous peer statuses/routes, not tickets, IDs, file paths or names.

## Verification for this audit

Rust workspace all-target checking, Clippy with warnings denied, format checking and frontend production compilation were successful. Seven non-network tests passed (settings, code parsing, paths and checkpoint recovery). The complete network suite could not bind UDP/TCP sockets in the execution sandbox: baseline and updated tests reported Operation not permitted. The public relay round-trip test is intentionally opt-in. No real Mac/Windows pair, campus network, physical roaming, live Bluetooth or phone test was available here. Browser-based visual checking was blocked by the missing configured Chrome browser; a local headless Brave attempt also could not start. The Mac release binary compiled; the standard Tauri bundle command was blocked by filesystem watcher restrictions, so a local test bundle was assembled from the existing app bundle metadata with the newly built binary and verified with ad-hoc code signing and ZIP integrity checks. The Windows cross-build could not fetch an uncached zip 9.10.0 dependency because external DNS is unavailable. A source archive is provided for building on Windows. The code changes and tests do **not** establish that live transfers already pass on eduroam; run the matrix before publishing.
