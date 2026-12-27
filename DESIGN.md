# Bloop desktop
Operate mode. The user specified a quiet native utility with a device toolbar, full-width drop target above nearby devices, ticket controls and a transfer list. Use system sans, tabular monospace for sizes, speeds and safety IDs. Reserve blue for primary actions, focus and active transfer progress. Use hairlines, 40px minimum targets, keyboard access and reduced motion.

## 0.6.0 screens
- Manage devices groups devices under people with a tier label. Per-person switches appear only where the tier allows. Mute, Pause holding, Revoke (one device) and Remove (a person) are single buttons. A key-change warning is a calm banner that locks switches until the user confirms or rejects.
- Ready to accept lists every file with its size and any sender previews, each with a checkbox. Held bundles on desktop also say when they expire ("Expires in 6 days"), from the person's limit or the sender's shorter hint. The phone web app has no holding area, so it has no such line.
- Notes are short plain text; Reply sits inline on requests and history entries. History shows person, device, route, files and Send again, with moved or deleted files flagged, never silently skipped.
- Phone web app mirrors these screens at 320 and 375 px. During a transfer it shows an inline "Keep Bloop open…" notice, not a modal.
- Settings is the single place for relay address and allowlist, hold timer, hold limits and download folder. It never lists features this version does not have.
- Every screen handles idle, pairing, connecting, transferring, held, offline and error states. No glows, gradients or dashboard metrics.

## Message (0.7.0)
- Off by default, with nothing on any screen but its switch in Settings. On, a friend who may write gets a Message button beside their device. No sidebar, tabs, feed or groups.
- A thread is a dialog over the main screen: search, messages, one field. Enter sends, Shift and Enter makes a new line, Escape leaves the search and then the thread, and the keyboard returns to the button that opened it.
- Files in a thread use the same request and held cards as the main screen, and show their own progress with pause, resume and cancel.
- Under each message of yours is one honest line: "Waiting for Maya · Expires in 30 days", "Delivered", "Read". Never "Sent" for something nobody confirmed.
- What was typed stays when sending fails or the thread is closed.
- On the phone a thread is a page of its own with a way back. Only the messages scroll. The microphone takes the place of Send while nothing is typed. While recording: the time, where it goes, and Stop. A note that has not gone out yet can be deleted; one that goes out as it is spoken cannot, and the page does not offer it.
- A notice on a locked phone always says the same: "Something is waiting for you. Open Bloop to get it." Never who or what.
