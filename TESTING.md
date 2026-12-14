# Testing bloop

What the machine already checks, and what only a person with real devices can check. The design is in `docs/connectivity.md`; the open hand tests are in `PROGRESS.md` under "NEEDS HUMAN".

## Automated (run these first)
| Command | What it covers |
| --- | --- |
| `npm run lint` | Types and style for web, shared and e2e |
| `npm test` | Unit tests (web, shared, pairing fixtures) |
| `cargo test -j 2 --manifest-path net/Cargo.toml` | Connectivity crate: transfers, pause and resume, Tor, relays, Capsule, Nearby, trust. `-j 2` avoids linker crashes (exit 143) on low memory |
| `cargo test --manifest-path filelayer/Cargo.toml` | Sealed chunks and manifests |
| `cargo test --manifest-path desktop/src-tauri/Cargo.toml --lib` | Offer, accept, pause commands; LAN Boost's bind scope, token, uploads and downloads |
| `npm run bench:boost` | The LAN Boost page in Chromium and WebKit on loopback, with no `crypto.subtle`: a 256 MiB file each way, checked byte for byte, with MB/s |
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
14. LAN Boost, Windows PC on eduroam to an iPhone (H5). Loopback numbers: `npm run bench:record -- boost`. On real devices:
    1. On the PC, connect to eduroam and install the built app. Pick a 1 GB file and a few photos.
    2. Open a room with the iPhone in Safari, also on eduroam. The connection badge should say Relay or Slow route; send a 100 MB file and note the MB/s.
    3. On the PC, tap the badge, then **Boost speed**, then **Start Boost**. Note whether the Wi-Fi code shows, or the "couldn't make its own Wi-Fi network" note (with its reason).
    4. On the iPhone, open the Camera, point it at code 1 and tap Join. Check that Settings > Wi-Fi shows the `bloop-…` network.
    5. Point the Camera at code 2 and open the link in Safari. Allow "Local Network" if iOS asks. The page should say "Connected to the computer." If it can't reach the computer, write down the link's address. If it isn't `192.168.137.1`, the access point uses another address that `boost/addr.rs` didn't pick.
    6. Tap **Send files to the computer** and pick the photos and a large video. Note the MB/s the page shows, and check the files are in the PC's save folder and open.
    7. On the PC, tap **Send files to the phone** and pick the 1 GB file. On the iPhone, tap **Download** and then **Save**, and save it to Files. Note the MB/s, and that the size matches.
    8. Watch the iPhone's memory during the 1 GB download: no crash or reload. Safari may keep the chunks in memory if it won't store them in IndexedDB.
    9. Tap **Stop Boost** on the PC. The `bloop-…` network should disappear, and the iPhone should go back to eduroam.
    10. Repeat steps 5 to 7 with the iPhone on the same home Wi-Fi as the PC, using the LAN link shown under the codes, without joining the PC's network.
    11. Write down every MB/s and anything a first-timer would trip over.

## When something fails
Use "Copy debug info" in the app: it lists the signaling events, candidate types, selected route and why the fallback did or did not take over. Paste it into the notes with the network names.
