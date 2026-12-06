# Bloop run 3 progress ("final dev build" pass)

Baseline: runs 1 and 2 merged into main. Their notes are in git history. Spec: docs/BLOOP_FINAL_PLAN.md.

| Task | Status | Notes |
|---|---|---|
| A1 Real-browser test set + error details | DONE | `npm run e2e:real` runs Edge + Brave (Chrome not installed here, skipped automatically). Failure cards have Details + Copy debug info. See run log. |
| A2 File transfers work everywhere | | |
| A3 Connections + ladder + DO relay | | |
| A4 App-layer encryption + key-change protection | | |
| A5 Join approval, lock, rate limits | | |
| A6 Design system + "bloop" wordmark | | |
| A7 Top-down room | | |
| A8 People, devices, recipients | | |
| A9 Files vs Chat, accept, request, pause/resume | | |
| A10 Fits on one screen | | |
| A11 Bloop sound | | |
| A12 Notifications | | |
| A13 Settings + Diagnostics | | |
| A14 Onboarding | | |
| A15 Standalone app + updates | | |
| B1 Lines, upgrades, achievements | | |
| B2 Web Push | | |
| B3 Sending extras | | |
| B4 Privacy tools | | |
| B5 Everyday settings | | |
| B6 Encrypted export (.bloop) | | |
| C1 Desktop LAN mode | | |
| C2 Bluetooth (experimental) | | |
| C3 Guest pass | | |
| F1 Polish pass | | |
| F2 Final check + TESTING.md + MORNING.md | | |

## Run log

### A1 (DONE)
- Added `npm run e2e:real` (projects real-chrome / real-msedge / real-brave, found by install path; Chrome is not installed on this machine so it is skipped). Specs: `e2e/real-files.spec.ts`, fixtures in `e2e/fixtures.ts` (path-based files copied to an OS-temp folder: 2 MB and 20 MB PDFs, PNG, JPG, 300 MB, 2 GB when 10 GB free, awkward names incl. %28, +, brackets, unicode, emoji).
- Failure cards now show a Details expander (step + raw error name/message) and Copy debug info (browser, OS, step, error, size, type; no contents), and log the same to the console. `docs/bug-console.txt` does not exist.
- **Result: the owner's "file couldn't be read" failure did NOT reproduce.** Tried: Edge and Brave, 2 MB/20 MB PDF, PNG, JPG, 300 MB, six awkward names, both directions, Choose-files input only (setInputFiles by path). All passed. Not yet tried (A2): drop, drop on a person, paste, iPhone Safari, a stale File after input reset.
- **A genuine failure reproduced instead: 2 GB file** in Edge and Brave. Receiver raw error: `QuotaExceededError: Failed to execute 'write' on 'FileSystemSyncAccessHandle': No space available for this operation` (step write); sender shows "the other device reported: storage". Cause: OPFS quota in fresh browser profiles. The test is marked `test.fail` until A2 fixes it.
- Checks: lint, 78 unit tests, build (110.7 kB initial JS), chromium + firefox Playwright (91 passed, 11 skipped), e2e:real (8 passed, 2 expected-fail).
