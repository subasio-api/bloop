# Bloop desktop
Operate mode. The user specified a quiet native utility with a device toolbar, full-width drop target above nearby devices, ticket controls and a transfer list. Use system sans, tabular monospace for sizes, speeds and safety IDs. Reserve blue for primary actions, focus and active transfer progress. Use hairlines, 40px minimum targets, keyboard access and reduced motion.

## 0.6.0 screens (automated checks only until the device tests are done)
- Manage devices groups devices under people with a tier label. Per-person switches appear only where the tier allows. Mute, Pause holding, Revoke (one device) and Remove (a person) are single buttons. A key-change warning is a calm banner that locks switches until the user confirms or rejects.
- Ready to accept lists every file with its size and any sender previews, each with a checkbox. Held bundles on desktop also say when they expire ("Expires in 6 days"), from the person's limit or the sender's shorter hint. The phone web app has no holding area, so it has no such line.
- Notes are short plain text; Reply sits inline on requests and history entries. History shows person, device, route, files and Send again, with moved or deleted files flagged, never silently skipped.
- Phone web app mirrors these screens at 320 and 375 px. During a transfer it shows an inline "Keep Bloop open…" notice, not a modal.
- Settings is the single place for relay address and allowlist, hold timer, hold limits and download folder. It never lists features this version does not have.
- Every screen handles idle, pairing, connecting, transferring, held, offline and error states. No glows, gradients or dashboard metrics.
