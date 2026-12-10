# Bloop v1.0 Owner Decisions

Status: APPROVED FOR v1.0 EXECUTION (2026-12-10)

## 1. Blueprint Reconciliation & Audit Sign-Off (A1–A20, AR-37)
- A1–A20 & AR-37: Approved as reconciled across `~/Desktop/blueprints/` (`phase1-traceability-ledger.md`–`phase6-sync-pack.md`, `AR-37`–`AR-39`, and `bloop-canonical-feature-summary.md`).
- Excluded / rejected technologies remain out: IPFS, NIP-59, BitTorrent trackers, and OHTTP are not used.
- Core protocol & runtime invariants remain enforced: SPAKE2 verification display, rotate-not-lock join behavior, Nostr kind `30078` / signaling rules, `storm` / `storm-max` profiles, desktop tray CPU/RAM bounds, and `record-bench.mjs` as sole benchmark writer.
- Do not modify the five core docs unless explicitly instructed.

## 2. NEEDS HUMAN Decisions
- **iPhone distribution:** Defer full iOS/mobile release to v1.1 until university enrollment in Apple's iOS Developer University Program and Xcode/iOS device testing are set up. Do not block v1.0 on iOS signing/distribution.
- **Download hosting:** Use GitHub Releases (`OWNER/REPO` and updater public key per `RELEASING.md` / `tauri.conf.json`) with zero Cloudflare hosting.
- **Browsers and trust:** Allow browser room sessions to use WebRTC/relay paths when needed for browser interoperability, while strictly enforcing `Untrusted` contact isolation (`Tor` and `Nearby` only via the shielded endpoint) for contacts in the app.
- **Installer budget (12 MB):** Do not let a strict 12 MB installer cap block required v1.0 desktop functionality; keep builds lean while accommodating necessary native/runtime components.
- **Home relay for browsers (C8):** Keep home relays **app-only** with certificate pinning for v1.0. Do not add a Let's Encrypt IP certificate (avoids public Certificate Transparency IP exposure and ACME port/renewal complexity).
- **WebTunnel bridges:** Keep Snowflake bridge fallback plus user-pasted / contact-shared bridge lines for v1.0; do not build Moat domain-fronting before v1.0.
- **Tor bridge helper binaries (`lyrebird`, `snowflake-client`):** Use local/approved tools if available; if network downloads or Go builds are restricted in the environment, record the exact missing artifact under `NEEDS HUMAN` without stalling unrelated v1.0 progress.
- **"Always hide Tor use" & optional home relay:** Keep both user toggles in v1.0 alongside Trust and Private mode.
- **Arti restricted discovery:** Approved for v1.0 as planned.
- **SPAKE2 crate:** Keep the current `spake2` crate for v1.0 as planned.
- **Nostr room codes:** Keep the current room code format and full-code topic derivation for v1.0 (relying on host `Allow` and safety-number verification).
- **Web Push (old B2):** Drop Web Push for v1.0.
- **Bluetooth scan-only spike (old C2):** Confirm Bluetooth is out of v1.0 scope and remove unused Bluetooth spike files/dependencies (`bluetooth.rs`, `docs/bluetooth.md`, `btleplug` / unused crates) cleanly.
- **Phone apps milestone (C12):** Defer full Android/iOS app milestones to v1.1 if Android SDK/NDK/JDK or Xcode/iOS 26 tooling is not present on the build machine; keep v1.0 focused on desktop + web completeness.
