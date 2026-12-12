# Bloop run 4: morning summary

## What got done
Items 1–18 of run 4 (full list: `PROGRESS.md` "Done"). In short: browsers and the desktop app connect over account-free paths only (Nostr signaling, public iroh relays, WebRTC, Nearby, Tor, Capsule); the Cloudflare Worker is gone; desktop sends and receives through `net/` with pause, resume, cancel and a queue; trust is enforced (Untrusted contacts get Tor and Nearby only); stability and Safari fallbacks were checked.

Item 18 (this one):
- `pr-review-toolkit` code review of the last 8 commits: no bugs found. One rule break, `net/src/outbox.rs` over 300 lines. Fixed by moving the end-of-send reason handling to `net/src/send_end.rs` (outbox is now back near 300 lines).
- Desktop app rebuilt with updater artifacts off: MSI 12.59 MiB, NSIS 9.33 MiB (`E:\BeamScratch\target\release\bundle\`). The first attempt died with a compiler crash and the next two builds passed, so I put it down to a transient resource problem.
- `TESTING.md` written (automated commands and the hand-test list).

## Test results
- `npm run lint`: clean.
- `npm test`: 470 passed (78 files).
- `cargo test -j 2 --manifest-path net/Cargo.toml`: all passed. Without `-j 2` the linker crashed once (exit 143, out of resources).
- The review commit touched only Rust, so Playwright was not re-run; the last `test:quick` pass is recorded in `PROGRESS.md`.

## What is open
- Item 19 (`[hard]`, the full `test:full` gate) is next and was not started: a normal run stops there.
- The 10 GB browser transfer did not finish inside 10 minutes; it is opt-in (`BLOOP_10GB=1`). See `TESTING.md`.
- All real-device hand tests are in `TESTING.md`. Nothing has been tried on a real iPhone, on eduroam transfers, or with the bridge helpers.
- Mobile (Android, iOS) is blocked on SDKs and a Mac.

## Risks
- Nothing is deployed; the web app is a static `web/dist` that needs any host with an SPA fallback.
- Not verified: n0 public relay rate limits for browsers, Windows installer behaviour on a clean PC.
