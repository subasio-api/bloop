# Releasing Bloop

GitHub Actions builds the Windows installers when a `v*` tag is pushed and
creates a draft GitHub Release. Build the Apple silicon Mac DMG locally and add
it to that draft before publishing.

This version does not check for or install updates inside the app. After a new
release is published, users download the installer for their operating system
and install it over the existing app.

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
   npm run tauri build -- --bundles dmg
   gh release upload v0.3.1 target/release/bundle/dmg/Bloop_0.3.1_aarch64.dmg
   ```

6. Confirm the draft has both the Windows installers and Mac DMG, then publish
   it from the GitHub Releases page.

The helper requires a clean working tree. Do not reuse a published tag.
