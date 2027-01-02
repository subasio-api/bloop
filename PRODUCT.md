# Bloop
A local-first file transfer utility for people moving files between personal computers, friends and phones on home, hotspot and campus networks. Devices talk over authenticated, end-to-end encrypted QUIC. Keep sharing immediate, permission visible and recovery predictable.

## 0.6.0 (device tests in [DEVICE_TESTS.md](DEVICE_TESTS.md); Android not tried)
- Transfers start at once, small files travel in bundles and interrupted files continue where they stopped (`bloop/2`). 0.4.2 devices keep working through `bloop/1`.
- Phone web app, free on GitHub Pages at `https://subasio-api.github.io/bloop/`, with a cue to keep Bloop open during transfers. That address is permanent.
- People and trust: devices group under a person with one of four tiers (My device, Trusted friend, Known contact, One-time guest). A changed identity key is never accepted silently. Devices saved by 0.4.2 load as one-device people.
- Away holding: people who are allowed may leave files when nobody answers in 60 seconds. Limits default to 2 GB per person, 10 GB total, 7 days.
- Previews and choosing files: up to 32 KB per preview; only ticked files are requested or unpacked.
- Notes, replies, history and Send again.
- Your own relay, set in Settings or built in with `BLOOP_RELAYS`, comes before the public ones. No relay is deployed.
- A plain notice when a slow shared relay carries a large transfer.

## Free, for good
No account, subscription, advertising, telemetry or Bloop server. GitHub hosts the downloads and the phone app's static files. Finding devices and the fallback relays use iroh's free public services, which are rate limited and not guaranteed.

## 1.0.0
What was built after 0.6.0, by the step it was built in. Everything is off until turned on. Automated checks only: no real phone, Windows hardware or second computer has run any of it.

1. **0.7.0, Message**: encrypted messages between your own devices and trusted friends, with replies, files, search and voice notes recorded on a phone.
2. **0.8.0, Reach Policy and Pulse**: rules for what your own devices may ask of each other, their status, and commands the person signs.
3. **0.9.0, Interact Voice and Unified Screen (Glass)**: calls, and showing or using one window.
4. **1.0.0, Reach Pilot**: an agent the person already uses may read windows that are not private, and clicks, types or runs only what they sign on their phone.
5. **After the pilot**: phones pair with phones and send each other files and messages; each feature has a place of its own on the phone and the desktop. A phone still cannot be called or reached.
6. **1.1.0, Reach rebuilt** (part of 1.2.0): one conversation with a computer, from a phone, another computer or at the computer itself. It runs commands, opens a real terminal and apps, and can hand plain words to a free model that runs on that computer and is downloaded only if wanted.
7. **1.2.0, Talk and Glass**: a chat screen with reactions, edits and groups of up to eight people, voice rooms without a server, then a whole computer of your own used from another one.
8. **1.2.0, faster and lighter**: files as fast as the line on networks that lose packets or mix them up, one small process in the background, and "Send with Bloop" in the menu of files.
