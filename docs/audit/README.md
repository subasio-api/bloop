# Bloop desktop audit

See the [follow-up phone and groups audit](phone/README.md) for the current transfer workflow, including explicit session shutdown.

Reviewed the remote default branch codex/desktop-preview at a63a0ab, two commits after v0.3.0. The older overnight-4 project has a different data model. Its mobile client and rooms are outside this build.

See the [v0.5.0 local release candidate report](release-candidate.md) for Stage 5 checks, updater and data-preservation evidence, and the open hardware, signing and deployment gates.

## 1. Find a computer — improved

The original Send to screen made nearby sending visible but gave no obvious path to manage devices. Devices now sits beside Send to. The initial expanded safety ID clipped the nearby label, so the peer button now allows more width.

![Original desktop](before1.png)
![Updated desktop](dark1.png)
![Updated light desktop](light1.png)

## 2. Save, name and group — improved

Settings emphasized copying a code, truncated the computer name and put the safety ID behind the truncation. Duplicate saves could revoke trust. The new Devices dialog shows the comparison ID on its own line. Saving is idempotent, Forget is explicit and trust remains separate. Names and groups have keyboard-accessible fields. Comma-separated membership lets one device belong to multiple groups, following the [Google Contacts labels model](https://support.google.com/contacts/answer/30970). Group filters narrow the target list. There is no automatic broadcast. Discovery still depends on multicast and same-network reachability. Verify IDs via a second channel when using a manual code.

![Original settings](before2.png)
![Updated Devices dialog](dark2.png)
![Light Devices dialog](light2.png)

## 3. Capture and send — partially verified

The tray shelf stages files for review. The optional clipboard shortcut immediately sends to the saved target shown in Settings. Neither flow requires screen recording. Finder workflow property lists and the macOS bundle's .bloop association were inspected. The Windows context menu script, OS drag events, Dock transitions and shortcut registration require native interaction checks. The existing desktop instance was left running.

![Shelf](dark4.png)

## 4. Transfer and recover — mixed

Native tests cover hash verification, corrupt partial data, interruption and reconnect, approvals, ticket revocation and queued delivery after two restarts. A restart test timed out once before route changes and passed on rerun. Discovery now supplies fresh addresses and wakes retries. Iroh selects encrypted paths using network conditions. This does not benchmark competing links. No physical roaming, sleep or throughput matrix was run.

The browser page originally promised uploads without an upload control. The updated page exposes file selection, stops claiming completion on a click and avoids writing session URLs to local storage. HTTP tests cover ranges, stale validators, no-clobber uploads and revocation. [HTTP range support](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Range_requests) lets clients request missing bytes. It cannot guarantee browser reload recovery. The private LAN bridge remains unencrypted and cannot protect against active network attackers. Use native transfers for confidential data.

![Mobile browser upload-only view](dark3.png)

## 5. Upgrade — release verification outstanding

The new settings migration backs up the original JSON, preserves unknown fields and rejects future versions. The updater relies on [Tauri signature verification](https://v2.tauri.app/plugin/updater/) and the previously configured project public key. Release signing, manifest publication, OS installer behavior, rollback and actual data preservation across upgrades need release credentials and disposable installations. Debug builds skip update checks. See [release procedure](../../RELEASING.md).

## Evidence and remaining risks

Desktop screenshots show the Vite frontend in Chromium at 740 × 680 with simulated native IPC and synthetic peer data. The mobile screenshot renders the actual empty phone HTML at 390 × 740. The shelf is a browser rendering at 320 × 140. These are visual checks, not live operating system tests. Keyboard-only navigation, screen readers, contrast across every state, text scaling, full six-state coverage, idle CPU, latency and memory budgets remain unverified. The native identity still uses a local file. Clipboard exports persist on disk. There is no complete encrypted-at-rest migration, one-click data export or independent secure-browser protocol in this pass.
