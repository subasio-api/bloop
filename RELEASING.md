# Releasing Bloop

GitHub Actions builds the Apple silicon Mac DMG and Windows installers when a
`v*` tag is pushed. It creates a draft GitHub Release with the installers.
Review the assets, then publish the draft from the Releases page.

This version does not check for or install updates inside the app. After a new
release is published, users download the installer for their operating system
and install it over the existing app.

## Make a release

1. Update the version in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`.
2. Commit and push the changes to the `codex/desktop-preview` branch.
3. Create and push a matching tag, for example `v0.3.1`:

   ```sh
   git tag -a v0.3.1 -m "Bloop 0.3.1"
   git push origin v0.3.1
   ```

4. Wait for the **Release Bloop** workflow to finish, then publish its draft
   release on GitHub.

The tag version must match the version in both configuration files. Do not
reuse a published tag.
