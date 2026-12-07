# Releasing bloop

Steps 1 to 6 are done once. Step 7 is every release. Nothing here has been run yet: the workflows have never executed on GitHub.

## Once

1. **Make a public GitHub repository** (create a GitHub account first if you need one). Public repositories get the build machines free. Everything in the repository and its history becomes public, so first look through `docs/`, `PROGRESS.md`, `OVERNIGHT.md` and the email address on your commits.

2. **Make the update signing key.** The desktop app only installs updates signed with it. In PowerShell, from the project folder:

   ```powershell
   npx tauri signer generate -w "$env:USERPROFILE\.bloop-keys\updater.key"
   ```

   Choose a password when asked. Keep the key and password somewhere safe: **if you lose them, installed apps can never update again**. Never put the `updater.key` file in the repository.

3. **Edit `desktop/src-tauri/tauri.conf.json`**, under `plugins` > `updater`:
   - `pubkey`: replace `REPLACE_WITH_UPDATER_PUBLIC_KEY` with the contents of `updater.key.pub` (the **public** one).
   - `endpoints`: replace `OWNER/REPO` with your GitHub name and repository, for example `alex/bloop`.

   Commit the change, merge your work into `main`, and push:

   ```powershell
   git remote add origin https://github.com/OWNER/REPO.git
   git push -u origin main
   ```

4. **Deploy the signaling Worker and set its secrets**, as in [DEPLOY.md](DEPLOY.md): `ICE_TOKEN_SECRET`, the TURN key (if you can get it free), and `RELAY_MODE`. VAPID keys are only needed once push notifications are built; they aren't yet.

5. **Add the GitHub secrets**: repository > Settings > Secrets and variables > Actions.
   - Secret `TAURI_SIGNING_PRIVATE_KEY`: the whole contents of `updater.key`. To copy it without showing it:
     `Get-Content "$env:USERPROFILE\.bloop-keys\updater.key" -Raw | Set-Clipboard`
   - Secret `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: the password from step 2.
   - **Variable** (the Variables tab) `VITE_SIGNAL_HOST`: your Worker's host without `https://`.

6. **Connect Cloudflare Pages so the web app deploys itself**: Cloudflare dashboard > Workers & Pages > Create > Pages > Connect to Git, and pick the repository.
   - Production branch: `main`
   - Build command: `npm run build`
   - Build output directory: `web/dist`
   - Environment variables: `VITE_SIGNAL_HOST` (as above) and `NODE_VERSION` = `24`

   Every push to `main` now updates the web app. A Pages project made by `npm run deploy:web` can't be connected to Git afterwards, so make a new one here.

## Every release

7. On `main`, with everything committed:
   1. Write what changed under `## Unreleased` in `CHANGELOG.md` and commit. (If you leave it empty after the first release, the commit titles are used.)
   2. `npm run release -- 0.2.0` sets the version, dates the changelog entry, commits and makes the tag `v0.2.0`. It never pushes.
   3. `git push origin main v0.2.0`
   4. Wait for **Actions > Release** to finish (Windows, two Macs and Linux, one after another). If its first step fails, it says which setup step is missing.
   5. Under **Releases**, open the draft. Check that it has installers and `latest.json`, then **Publish**. Installed desktop apps only see published releases.

## What people see when installing

The apps aren't signed with a paid certificate, so the first launch warns:

- **Windows:** "Windows protected your PC" > **More info** > **Run anyway**.
- **macOS:** right-click the app > **Open**. On newer macOS: try to open it, then System Settings > Privacy & Security > **Open Anyway**.
- **Linux:** make the AppImage executable, or install the `.deb`.
- **iPhone and iPad:** there is no app to download. Open the website in Safari > Share > **Add to Home Screen**.

## How updates reach people

- **Web app:** after a deploy, an open bloop shows "A new version of bloop is ready. Update".
- **Desktop app:** it checks on launch and from Settings > About > **Check for updates**, downloads in the background, and installs only after you tap Update while nothing is being sent or played.
