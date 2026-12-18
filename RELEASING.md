# Releasing Bloop

GitHub Actions builds the Apple silicon Mac DMG and Windows installers when a
`v*` tag is pushed. It creates a draft GitHub Release with the installers.
Review the assets, then publish the draft from the Releases page.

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
4. Wait for the **Release Bloop** workflow to finish, then publish its draft
   release on GitHub.

The helper requires a clean working tree. Do not reuse a published tag.
