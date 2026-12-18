# Releasing Bloop

GitHub Actions builds the Windows installers when a `v*` tag is pushed and
creates a draft GitHub Release. Build the Apple silicon Mac DMG locally and add
it to that draft before publishing.

Release builds check GitHub at startup and every six hours outside offline-only mode. Tauri verifies the downloaded installer against the public key configured for this repository. The app holds it in memory and attempts installation on idle tray Quit. Existing v0.3.0 clients have no updater and require a manual installation first.

Before tagging, verify ownership of the pinned key from origin/overnight-4. Configure TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD as GitHub Actions secrets and in the local release environment. Never add private keys to this repository. Stop the release if the signing key does not match. See [Tauri signing](https://v2.tauri.app/plugin/updater/).

## Make a release

1. Commit your app changes and push them to `codex/desktop-preview`.
2. Run the release helper with a new version, for example:

   ```sh
   npm run release -- 0.3.1
   ```

   It updates the app versions, commits them and creates tag `v0.3.1`.
3. Copy and run the two `git push` commands it prints.
4. Wait for the **Release Bloop** workflow to finish. It builds the Windows
   installers and creates a draft release.
5. On a Mac, build and upload the matching DMG. For example:

   ```sh
   npm run tauri build -- --config src-tauri/updater.conf.json --bundles app,dmg
   gh release upload v0.3.1 target/release/bundle/dmg/*.dmg target/release/bundle/macos/*.app.tar.gz target/release/bundle/macos/*.app.tar.gz.sig
   ```

6. Download the draft latest.json. Preserve the Windows records and add platforms.darwin-aarch64 with the archive's exact GitHub asset URL in url and the contents of its .sig in signature. Replace the draft latest.json. Verify the manifest version and every target URL.
7. Test a valid upgrade and a tampered archive on disposable Windows and Apple silicon installations. Verify contacts, identity, groups, pending jobs, partial files, clipboard data and downloads. Test active-transfer deferral, offline mode, dismissal and rollback from backups. Only then publish the draft. OS code signing and notarization remain separate steps.

The helper requires a clean working tree. Do not reuse a published tag.
