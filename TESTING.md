# Testing bloop

What the machine already checks, and what only a person with real devices can check. The design is in `docs/connectivity.md`; the open hand tests are in `PROGRESS.md` under "NEEDS HUMAN".

## Automated (run these first)
| Command | What it covers |
| --- | --- |
| `npm run lint` | Types and style for web, shared and e2e |
| `npm test` | Unit tests (web, shared, pairing fixtures) |
| `cargo test -j 2 --manifest-path net/Cargo.toml` | Connectivity crate: transfers, pause and resume, Tor, relays, Capsule, Nearby, trust. `-j 2` avoids linker crashes (exit 143) on low memory |
| `cargo test --manifest-path filelayer/Cargo.toml` | Sealed chunks and manifests |
| `cargo test --manifest-path desktop/src-tauri/Cargo.toml --lib` | Offer, accept, pause commands |
| `npm run budget` | Initial JS, room chunk, CSS, first screen under 1 s |
| `npm run test:quick` | Unit tests plus Chromium, about 5 min |
| `npm run test:full -- <stage>` | One stage at a time (see `CLAUDE.md`); `human` uses real Edge and Brave with default flags |

Hostile networks are simulated in tests: UDP blocked, relay only, Tor only, Nearby, Capsule. Each proves a transfer completes.

## Hand tests (path chosen and MB/s for each pair)
Taken from `docs/connectivity.md`. Done so far: UDP, IPv6, NAT and relay latency on eduroam and on mobile data (all in `docs/connectivity.md`).

1. Diagnostics on home Wi-Fi.
2. Transfer between: eduroam and mobile data; eduroam and home; eduroam and eduroam (different buildings); eduroam and eduroam, same room, Nearby off then on.
3. Nearby: Windows to iPhone, Windows to Android, iPhone to Android.
4. Block n0's relays in the Windows hosts file; the transfer must still finish through the home relay or Tor.
5. Private mode on eduroam: plain Tor, then with Snowflake or WebTunnel (put `lyrebird.exe` and `snowflake-client.exe` in `<app data>/tor/helpers/`).
6. Home relay at home: start it, check the router's port entry, stop it, check the entry is gone.
7. Capsule: export a `.beam` file to a USB stick, import on the peer; a third device must get `NotForYou`.
8. Two copies of the built app on one PC (needs `tauri-driver` and `msedgedriver`, not installed on the dev PC).
9. Install `Bloop_0.1.0_x64-setup.exe`; check startup, Desktop Save and drag and drop.
10. Two machines direct or on a cable: target 150 MB/s or more.
11. 10 GB browser transfer: `BLOOP_10GB=1 npx playwright test --project=real-msedge -g "stays under 500"` (45-minute limit; needs 45 GB free).
12. Real iPhone and Safari: Settings, Connection test, then install and send a file.
13. Single-file build (`npm run build:single`) opened from disk in Firefox and Safari.

## When something fails
Use "Copy debug info" in the app: it lists the signaling events, candidate types, selected route and why the fallback did or did not take over. Paste it into the notes with the network names.
