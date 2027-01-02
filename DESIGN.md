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
- Off by default: then only its place at the top and its switch in Settings show (see Finding things). On, whoever may write gets a Message button on their device.
- Messages is a screen of its own (1.2.0, replaces "no sidebar, feed or groups" and "a thread is a dialog"): people and groups on the left, the conversation in the middle, who is in the group on the right. In a narrow window, and on the phone, they are pages. Enter sends, Shift and Enter makes a new line, Escape goes one step back. ⌘K, on Windows Ctrl K, jumps to a person, a group or a message.
- A group's voice room is one row above its messages: who is inside, and Join. Nothing rings, and leaving ends it for nobody else. Calling one person still rings.
- Whoever is in a call or a room keeps one bar at the bottom of every screen: who is there, who speaks, Mute, Deafen, Leave. Who speaks is said by a ring and in words for a screen reader, never by color alone.
- No counts of anything but unread messages, no badges to collect, no invitations to come back.
- Files in a thread use the same request and held cards as the main screen, and show their own progress with pause, resume and cancel.
- Under each message of yours is one honest line: "Waiting for Maya · Expires in 30 days", "Delivered", "Read". Never "Sent" for something nobody confirmed.
- What was typed stays when sending fails or the thread is closed.
- On the phone a thread is a page of its own with a way back. Only the messages scroll. The microphone takes the place of Send while nothing is typed. While recording: the time, where it goes, and Stop. A note that has not gone out yet can be deleted; one that goes out as it is spoken cannot, and the page does not offer it.
- A notice on a locked phone always says the same: "Something is waiting for you. Open Bloop to get it." Never who or what.

## Finding things (after the 1.0.0 pilot, 27 December 2026)
- The owner turned everything on and could not find or understand any of it. So each feature has a place: Send, Messages, Calls, Reach. On the desktop they are a row under the header; on the phone they are tabs at the bottom, with Settings last. This replaces "no tabs" and "nothing on any screen but its switch".
- A place is there while its feature is off. It then says what the feature is for, the steps on both devices, and has the one button that turns it on. On, it lists who it works with, one main action each. Somebody not allowed yet gets Allow right there, never a dead end. "How it works" stays below.
- **Reach is a conversation** (1.1.0). What was asked, each command with what it wrote, and what came of it stand one under the other, like in a chat; one field at the bottom, with Ask and Command. It is the same on the phone and the desktop, from the same code. What waits for a yes takes the place of the field and shows exactly what would run. The computer's state is one line that opens.
- Allow is one button with no length of time to choose. "Reach is live" is only shown when something can really happen, so it keeps its meaning.
- **The whole screen** (1.2.0) is one row above the conversation: what it is, Automatic, Game or Sharp, and Connect. The row says how it goes, and what to do when it doesn't. Where the other person's yes is missing there is no button that only fails, but the way to that yes. At the computer that would be seen, what it shows stands before the button. The conversation keeps its field in sight.
- The model is explained before it is downloaded: what it does, its size, the space left, its license. Everything but Ask works without it, and the page says so.
- People see Messages, Calls and Reach. Bloop Message, Interact and Reach are names for the documents and the code.
- A device card on the desktop carries every action it has: Message, Call, Reach. On the phone the dots beside a device open its page with the same actions, its safety code, Rename and Disconnect.
- Settings, on both: Features first, then the rest in groups, and About with the version and this device's safety ID last.
- A phone that does not answer is asleep, which is normal. The words say what to do: open Bloop on it.
