# Bloop
A local-first file transfer utility for people moving files between personal computers, friends and phones on home, hotspot and campus networks. Desktop and CLI use authenticated QUIC. Browser access requires a trusted LAN. Keep sharing immediate, permission visible and recovery predictable.

## 0.5.0 direction (in progress, not released, not tested on real devices)
Only automated checks back the items below; none has run on real Macs, Windows PCs or iPhones, across two networks, or against a running relay. See README "In progress for 0.5.0".
- People and trust: devices group under a person with one of four tiers (My device, Trusted friend, Known contact, One-time guest). A changed identity key is never accepted silently. Devices saved by 0.4.2 load as one-device people.
- Away holding: trusted friends who are allowed may leave files when nobody answers in 60 seconds. Limits default to 2 GB per person, 10 GB total, 7 days.
- Previews and choosing files: up to 32 KB per preview; only ticked files are requested or unpacked.
- Notes, replies, history and Send again.
- Phone web app with a keep-Bloop-open cue during transfers. Permanent web address is an owner decision.
- Your own relay (built in with `BLOOP_RELAYS`) is each device's home relay and is tried before the public ones. If it is not reached, devices use the public relays and go back to yours by themselves once it answers and nothing is moving. No relay is deployed and no speed is measured.
- Bloop Message and Bloop Interact are listed off in Settings → Modules and are not in this version.
- Unchanged: zero subscriptions, zero telemetry, and v0.4.2 devices keep working.
