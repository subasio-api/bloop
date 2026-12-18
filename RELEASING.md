# Publish a Bloop release

Use the Apple silicon Mac with Rust, Node 22, Xcode tools and GitHub CLI signed in with repo and workflow access. Keep the private signing key and password in GitHub Actions secrets. The Mac only needs the public key in src-tauri/tauri.conf.json.

1. Finish and commit your changes on codex/desktop-preview. Edit ui/changes.json with this release's short user-facing changes. Both the app and GitHub use that list.
2. From the project root, run the following with a new higher version.

```sh
git add ui/changes.json
git commit -m "Update Bloop release notes"
npm run ship -- 0.4.1
```

3. Follow [Release Bloop](https://github.com/subasio-api/bloop/actions/workflows/release.yml). The command queues publication. Wait for the release job to finish and confirm the [latest release](https://github.com/subasio-api/bloop/releases/latest) and [updater feed](https://github.com/subasio-api/bloop/releases/latest/download/latest.json).

The command creates a version commit and tag, checks the Mac build, packages a DMG and updater archive, pushes the branch and tag together and uploads a draft. The Windows runner verifies the Mac hashes, builds the Windows installers and signs the updater downloads. It checks the embedded public key, version binding and GitHub upload digests before making the draft public. The separate Verify Bloop workflow tests branch pushes. Never publish a failed draft by hand.

For transient runner failures, rerun the failed release job on GitHub. If the local command stops before dispatch, retry the same command at the same tagged commit. Never move a pushed tag. Fix code failures in a new version. Do not replace the signing key without a migration plan for installed clients.

Bloop through v0.3.0 requires one manual installation. v0.4.0 and later check on startup and every six hours outside offline-only mode. Updates install on idle tray Quit. App data stays outside the bundle. Test migrations on disposable profiles before shipping. Tauri signatures do not provide macOS notarization or Windows Authenticode signing.
