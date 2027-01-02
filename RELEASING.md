# Publish a Bloop release

Use the Apple silicon Mac with Rust, Node 22, Xcode tools and GitHub CLI signed in with repo and workflow access. Keep the private signing key and password in GitHub Actions secrets. The Mac only needs the public key in src-tauri/tauri.conf.json.

0. Publish the phone app first, so computers never show a QR code for a page that is not there: run [Publish phone app](https://github.com/subasio-api/bloop/actions/workflows/pages.yml) on GitHub and open <https://subasio-api.github.io/bloop/>. Pushing the version tag in step 2 publishes it again. It needs a one-time setup in the repository's settings: Pages → Source "GitHub Actions", and Environments → `github-pages` → allow the tag pattern `v*`.
1. Finish and commit your changes on codex/desktop-preview. Edit ui/changes.json with this release's short user-facing changes. Both the app and GitHub use that list.
2. From the project root, run the following with a new higher version.

```sh
git add ui/changes.json
git commit -m "Update Bloop release notes"
npm run ship -- 0.6.0
```

3. Follow [Release Bloop](https://github.com/subasio-api/bloop/actions/workflows/release.yml). The command queues publication. Wait for the release job to finish and confirm the [latest release](https://github.com/subasio-api/bloop/releases/latest) and [updater feed](https://github.com/subasio-api/bloop/releases/latest/download/latest.json).

The command creates a version commit and tag, checks the Mac build, packages a DMG and updater archive, pushes the branch and tag together and uploads a draft. The Windows runner verifies the Mac hashes, builds the Windows installers and signs the updater downloads. It checks the embedded public key, version binding and GitHub upload digests before making the draft public. The separate Verify Bloop workflow tests branch pushes. Never publish a failed draft by hand.

For transient runner failures, rerun the failed release job on GitHub. If the local command stops before dispatch, retry the same command at the same tagged commit. Never move a pushed tag. Fix code failures in a new version. Do not replace the signing key without a migration plan for installed clients.

## Without the Mac

Windows and the phone app can be released from any computer that may push. A Mac then keeps its version, and the release page says so. The Mac follows with `npm run ship` and the next version number.

1. Commit everything on `codex/desktop-preview`, set the version with `scripts/version.mjs`, and write `without the Mac` into the message of the last commit.
2. Push the branch and wait for Verify Bloop to pass.
3. Tag that commit `vX.Y.Z` and push the tag. Release Bloop makes the draft, builds for Windows and Linux, tries the Linux app on a screen that is not there, tests, signs, checks and publishes it. Publish phone app runs for the same tag.

## Mac signing certificate

From 0.7.0 every Mac build is signed with one certificate, made once with `sh scripts/mac-signing.sh setup <backup file>`. The key lives in the login keychain and in the backup, locked with a passphrase; neither belongs in this repository. `npm run ship` stops without it. On another Mac, use `restore <backup file>`. Losing both means a new certificate, and every Mac asks for Bloop's permissions again. It is not an Apple certificate, so the first-open warning stays.

Step by step, with a sheet to fill in: `docs/mac-signing.md`.

`sh scripts/mac-signing-test.sh` checks the setup in a keychain of its own. `scripts/mac-permission/try.sh` checks a real permission across two updates and needs a person.

Bloop through v0.3.0 requires one manual installation. v0.4.0 and later check on startup and every six hours outside offline-only mode. Required updates (see below) install from the blocking update screen.

## Required updates

Starting with the build that contains `crates/transfer-core/src/update.rs`, a release on a newer release line (higher `major.minor`, for example 0.4.2 → 0.5.0) is required. From 1.0.0 on every newer release is required, a patch as well: the owner decided this on 27 December 2026. Copies of 0.5 and 0.6 still treat a patch on their own line as optional and install it on Quit. `latest.json` is not signed, so nothing in it can make a release required or optional. The rule is built into the app. A release becomes required only after its download passes the signature check against the built-in public key, and only if that signature's trusted comment binds the same version the feed names. An unreachable feed or a badly signed release never blocks anyone.

While a required release waits, the window shows a full-screen update screen with no dismiss button, and the core refuses new sends, pairing and phone sharing. Running transfers, held files, history and replies keep working. "Update and restart" waits until no transfer is running and phone sharing is off. If the download or install fails, the screen offers Try again and Download from GitHub, and Bloop does not touch the old copy or local data on failure. This is covered by offline tests only. No signed update has been installed, interrupted or failed on a real disk, and OS installer behavior is unverified. A required release that failed is checked again every 15 minutes.

Peer minimum: `MIN_PEER` in `update.rs` is the oldest peer release this build works with (still 0.4.2). Desktop copies now write their release number after offers to saved devices, as a trailing field after the existing preview block, so no wire struct changes and v0.4.2 ignores it. The receiver turns away an offer from a device whose stated or saved release is below `MIN_PEER` and shows the sender why. The desktop saves what it heard with the device and won't start new sends to a device known to be below the minimum. A peer that says nothing (v0.4.2, or a phone page built before this rule) is never judged on a guess. The personal relay can't see releases, so its only enforcement is the allowlist Settings prepares. That list leaves out saved devices known to be below `MIN_PEER` (the core's `outdated_keys`) and names them in a comment. A list the owner already pasted changes only when they paste a new one.

The phone page follows the same rule. It states `protocol::RELEASE` after an empty preview block in every offer, so v0.4.2 and earlier 0.5 builds read the offer unchanged. It turns away an offer from a computer that states a release below `protocol::MIN_PEER_RELEASE` before asking or storing anything, and shows why. It refuses to send to a computer that stated an outdated release in this session; that knowledge is dropped with the refusal, so Retry works once the computer is updated. A Rust test keeps `MIN_PEER` equal to `MIN_PEER_RELEASE`, and `protocol::RELEASE` equal to the version in `src-tauri/Cargo.toml` and `tauri.conf.json`. `npm run release` and `npm run ship` change all of them together (`scripts/version.mjs`). Devices migrated from v0.4.2 are labelled `0.4.2` until they say otherwise, so raising `MIN_PEER` above 0.4.2 also needs a policy for those labels and for silent peers.

Settings across updates (`crates/transfer-core/src/settings_file.rs`): `settings.json` carries a `schema` number (`SCHEMA` in `src-tauri/src/main.rs`, currently 1). Before any build upgrades settings from schema `n`, it must write the unchanged file to `settings-v{n}.backup.json`. Every save first copies the file it replaces to `settings.previous.json`. If a file can't be read, or was written by a newer Bloop (an update undone by reinstalling this release), it is never overwritten: it is renamed to `settings-unreadable-<time>.json` or `settings-from-newer-bloop-v<n>-<time>.json`. Bloop then opens this release's backup, or failing that the previous save, and says which file it opened and that later changes are not in it. It starts with new settings only if no readable copy exists, and it says so then too. Future releases that raise `SCHEMA` must keep the backup rule.

Other data across updates: the identity key (`identity`) is never regenerated over an existing file. If it can't be read, Bloop refuses to start rather than replacing it. An unreadable `history.json`, whether damaged or written by a newer Bloop, is kept as `history.damaged.json`, then `history.damaged-2.json` and so on. An earlier kept copy is never replaced. If the file can be neither moved nor copied, history is not saved over it that run. In the held area (`Held.noindex`), startup cleanup only removes what no build could open again: unsealed transfers this build can read, folders without an index (no key), and removals cut off after the key was zeroed. A held transfer whose index this build can't read is never listed, expired, unpacked or removed. It is announced once, and its bytes still count toward the overall held cap. Future releases that change the held index or history format must keep readers of the old form, or keep these rules.

Limits: copies older than this build don't know the rule. v0.4.x copies still update only on Quit and can't be blocked remotely, and nothing stops an old copy from making direct connections. Offline-only mode never checks, so it never blocks. There is no optional release from 1.0.0 on: everyone who is online gets the full-screen update, also for a patch. App data stays outside the bundle. Test migrations on disposable profiles before shipping. Tauri signatures do not provide macOS notarization or Windows Authenticode signing.
