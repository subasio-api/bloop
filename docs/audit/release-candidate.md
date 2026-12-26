# Bloop v0.5.0 local release candidate: Stage 5 verification report

> History: this describes the 0.5.0 candidate, which was never released. Its work is part of 0.6.0; see `SPEC.md` for how 0.6.0 behaves.

Status: local candidate for owner review. This is not a release. Nothing was published, pushed, deployed or signed, and no account was changed. Do not treat any line below as release readiness.

This report only states what the repository's own source and tests show. Supervisor results come from the offline run named in each section. Anything needing hardware, credentials or a live service is in the last two sections.

## 1. Automated checks (offline supervisor run)

The latest supervisor run reported "Offline checks passed, other gates unverified". The run covers:

- WASM build, TypeScript, Vite web and Vite ui builds.
- The full Playwright mocked-origin suite in `web/e2e` at 320, 375 and 1280 widths, plus a Chromium boot smoke test.
- A subset of core Rust unit tests and two transfer tests.

Not run by the supervisor: the whole Rust suite, the internet-dependent tests (3 skipped in the v0.4.2 baseline), and any socket, hardware or live pairing test. The previously skipped network tests have not been run against a personal relay or staging relay.

## 2. Stage 5 scope against the spec

| Spec item | Local state | Evidence |
| --- | --- | --- |
| Mandatory in-app update from GitHub Releases | Implemented. Blocking screen has no dismiss, Try again and Download from GitHub on failure, old copy and data untouched on failure. | `crates/transfer-core/src/update.rs` tests: `only_a_verified_required_download_blocks`, `a_feed_cannot_relabel_a_signed_download`, `installing_waits_for_transfers_and_failure_can_be_retried`, `an_interrupted_required_download_keeps_the_block_and_retries_cleanly`, `a_required_update_stops_new_sends_pairing_and_phone_sharing_only`, `an_optional_update_never_blocks` |
| Authenticated update verification | Tauri signature against the built-in public key. The signed trusted comment must bind the version the feed names. The unsigned feed cannot make a release required. | `the_signed_version_comes_from_the_trusted_comment`, `a_feed_cannot_relabel_a_signed_download` |
| Minimum protocol in client and phone page | `MIN_PEER` and the phone's `MIN_PEER_RELEASE` are tied by a Rust test. Peers that state nothing are never judged on a guess. | `the_phone_and_desktop_share_one_minimum_and_one_release`, `peers_below_the_minimum_are_named_and_unknown_peers_are_not_guessed`, `the_current_minimum_refuses_nobody_that_speaks_v042` |
| Minimum protocol at the relay | Limited by design. The stock `iroh-relay` cannot see releases. The only lever is the device allowlist Settings prepares, which omits devices known to be outdated. A list already pasted changes only when pasted again. | Rust test `view_flags_only_devices_known_to_be_below_the_minimum`; Playwright test `the relay allowlist leaves out devices known to run an outdated release`; `relay/README.md` |
| Personal relay preference | One setting in Settings, with the allowlist helper. Path order stays automatic. | Settings UI and the Playwright suite. Live path selection is not tested (section 5). |
| Settings as single source of truth | Download folder, hold wait, shared hold space, personal relay and the Modules panel each appear once, in Settings. Per-person hold limits live under Manage devices. Modules are shown off and cannot be switched on in this version. | Playwright `web/e2e/settings-panel.spec.ts`. Rust test `settings_offers_exactly_what_the_core_accepts` ties the UI's hold-wait, total and relay-length choices to the core's. |
| Data preservation across updates | Settings: schema number, pre-upgrade backup, previous-save copy, newer-version files kept aside. Identity is never regenerated. Damaged history is kept, never replaced. Held area startup cleanup removes only what no build could open. | `settings_file.rs` tests including `settings_from_a_newer_bloop_are_kept_and_the_pre_update_copy_opens`, `an_upgrade_cut_off_after_the_backup_runs_again`, `an_older_file_is_never_replaced_without_its_backup`, `with_no_sound_copy_bloop_starts_fresh_and_keeps_everything`. Procedure in `RELEASING.md`. |
| v0.4.2 wire compatibility | The release number is a trailing field after the preview block, so no wire struct is widened. | Source and the update tests above. No live v0.4.2 peer was used. |

Whether `receive` (pulling a ticket in) should be refused while a required update waits is open. It is allowed today because it only brings data in. Owner decision.

## 3. Data and migration disclosures

- Only the schema-1 settings path has migration tests. No test migrated a real user profile. Do not run destructive migrations on real data.
- Persistent data lives outside the application bundle.
- An interrupted download and a settings upgrade whose backup cannot be written (a stand-in for a full disk) are covered by state and file tests. In those tests, nothing partial installs and the older file stays. The update is held in memory and checked against its signature before install. A real full disk during the OS installer step has not been tested.
- Browser origin changes wipe browser-bound phone identities. The origin lock remains the owner's decision (spec section 6, item 1).
- Raising `MIN_PEER` above 0.4.2 needs a policy for devices labelled `0.4.2` by migration and for peers that state no release.

## 4. Limits that no local work can remove

- Installed copies older than this build cannot be forced to update or disabled remotely. v0.4.x only updates on Quit.
- Direct connections from old copies cannot be shut off everywhere.
- Offline-only mode never checks for updates, so it never blocks.

## 5. Unverified: hardware, signing and deployment gates

Each of these is outstanding and none was exercised:

- A real signed update installed, interrupted or failed on a real disk, including OS installer behavior and rollback.
- macOS (Apple Silicon), Windows 10/11 and iPhone Safari PWA runs of the spec matrix: same LAN, cross-NAT/eduroam/cellular via personal relay, away-hold, selective accept, notes and replies, v0.4.2 interoperability.
- macOS notarization and Windows Authenticode signing. Tauri signatures provide neither.
- Release signing key, `latest.json` publication and the GitHub Actions release workflow.
- A running `iroh-relay`: the allowlist key syntax, token authentication, QUIC window and pacing behavior over a high-bandwidth-delay path, and measured throughput for direct, personal relay and public relay. The spec gate needs those numbers logged.
- PWA deployment at the locked production origin.
- Final release notes review for zero unverified claims.

## 6. Owner review gate

Stop here. Decisions needed: relay hosting, the `receive` question above, the `MIN_PEER` raise policy, and the production origin. Stages 6 and 7 are not started.
