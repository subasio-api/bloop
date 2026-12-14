# bloop

Free, end-to-end encrypted file and text sending between devices. React PWA and a Tauri desktop app; no servers of our own (public Nostr relays signal, public iroh relays relay).
Rules and goals: `OVERNIGHT.md`. What's next: `PROGRESS.md`. Spec: `docs/BLOOP_FINAL_PLAN.md` (OVERNIGHT.md wins).
Connectivity: `docs/connectivity.md` is the source of truth; its new Rust crates (first: `net/`) get listed under Folders once added.

## Folders
Module map and why each dependency is there: `docs/architecture.md` (update it when either changes).
- `web/src/mesh.ts`: the room session; ties the parts below together (`mesh.door`, `.sender`, `.receiver`, `.messages`, `.games`)
- `web/src/room/`: texts, chat, linking, decor messages; alerts; changed-key check
- `web/src/store.ts`: app state (zustand); `prefs.ts`: what is saved on the device; `web/src/main.tsx`: entry
- `web/src/transport/`: signaling over Nostr relays (`signaling.ts`, `signalSocket.ts`; the room the devices keep is `nostr/room.ts`, the socket `nostr/socket.ts`; pairing meets there too: `pairMailbox.ts`; public hosts in `lib/publicSignal.ts`), peers (`peer.ts`, `roster.ts`), the door (`door.ts`), relay and WebRTC routes (`link.ts`, `direct.ts`; relay frames through an iroh relay: `frameRoutes.ts`, client in `iroh/`), reload seat, connection log
- `web/src/transfer/`: sending (`sender.ts`), receiving (`receiver.ts`), send queue, encryption worker; app-to-app iroh route with fallback (`iroh.ts`, `irohReceive.ts`, `outgoing.ts`)
- `web/src/lib/`: crypto, PAKE, storage worker, people, decor, games (`gameCtl.ts`, rules in `game/`), notifications, sound, updates; `pairing/` (port of `net/` pairing, checked by `net/tests/fixtures/`) and `contacts.ts`
- `web/src/platform/`: device and browser checks, desktop (Tauri) helpers, notifications, saving, audio, WebRTC detection, storage backends (OPFS, database, memory)
- `web/src/ui/`: screens (`Home`, `Room`, `People`, `Chat`, `Settings`), plus `room/` (header, alerts, tabs, empty room), `people/` (desks, menus, badges), `settings/`, `games/`, `decor/`, `pair/` (Add a person) and `nearby/` (Nearby and Boost speed, app only)
- `web/src/boost/` and `web/boost.html`: the LAN Boost page a phone opens on the computer's own Wi-Fi (desktop build only; plain HTTP, no `crypto.subtle`)
- `web/src/selftest/`: the connection self-test; `web/src/pake/`: built SPAKE2 WebAssembly; `web/src/filelayer/`: built file layer WebAssembly
- `web/public/`: icons, sounds, service worker extras
- `shared/src/`: room codes, word list, signaling protocol
- `desktop/src-tauri/`: Tauri app (Rust); tray, close to tray, single instance (`src/tray.rs`, `tray_state.rs`), launch at login (`src/autostart.rs`); `src/native/`: offer, withdraw and accept commands with progress events, picked-file reads for the old path, and pause, resume and cancel (`commands.rs`, `event.rs`, `picked.rs`, `read.rs`, `receiving.rs`), the home relay switch (`home_relay.rs`), the Nearby access point (`nearby/`), and LAN Boost's HTTP server for a phone's browser (`boost/`; loopback runner `examples/boost_serve.rs`); `pake/`: SPAKE2 Rust source
- `net/`: Rust connectivity crate (iroh, post-quantum TLS: `endpoint.rs`, `tls.rs`; identity and endpoint keys: `identity.rs`, `vault.rs`, `keystore.rs`; pairing: `pairing.rs`, `pair_code.rs`, `safety.rs`; per-connection proof: `auth.rs`; rendezvous records: `rendezvous.rs`, `record.rs`, found by `lookup.rs`, `lookup/find.rs` (contacts: `contact_book.rs`; Untrusted contacts get the Tor-only shielded endpoint: `shield.rs`) on the DHT and Nostr: `board.rs`, `nostr.rs`, `nostr_relays.rs`, and on the local network: `local.rs`; Nearby join code and link: `nearby_code.rs`, `nearby.rs`; the file layer comes from `filelayer/` (re-exported); disk: `file_source.rs`, `file_sink.rs`, `placement.rs`, `safe_name.rs`, `disk_error.rs`; parts of a file: `part.rs`, `part_sink.rs`; a whole transfer: `outgoing.rs`, `incoming.rs`, over iroh connections (one lane each): `transfer.rs`, `send.rs`, `receive.rs`, `transfer_error.rs`; offers fetched once accepted: `listing.rs`, `outbox.rs`, `fetch.rs`, `ticket.rs`, `meter.rs`, paused and resumed: `resume.rs`; path racer (pure logic): `racer.rs`, connect or offer a Capsule: `reach.rs`; connection test (UDP, IPv6, NAT type, relays, Tor; keeps no address): `diagnose.rs`; Capsule (`.beam` file for a paired contact): `capsule.rs`, `capsule_error.rs`, `capsule_files.rs`; fed by a connection's paths with a Tor hook: `route_watch.rs`; Tor as an iroh transport: `tor_transport.rs`, path ladder as iroh's path selector: `path_rank.rs`, connecting with the racer (and Private mode): `tor_route.rs`; reaching Tor where it is blocked (plain, then WebTunnel, then Snowflake; "Always hide Tor use"): `tor_access.rs`, bridge helpers and lines: `bridges.rs`; home relay (off by default, pinned certificate): `home_relay.rs`, `relay_trust.rs`; Tor through Arti: `tor.rs`, onion service with restricted discovery: `onion.rs`; tests in `net/tests/`, seal and transfer benchmarks in `net/examples/`)
- `filelayer/`: Rust file layer, pure, no I/O (sealed chunks: `chunks.rs`, `chunk_progress.rs`, `file_key.rs`, `file_error.rs`; manifest: `manifest.rs`, `manifest_entry.rs`), used by `net/`; `filelayer/wasm/`: the same for browsers (`npm run filelayer` builds `web/src/filelayer/pkg/`, loaded on first use by `web/src/transfer/fileLayer.ts`); vectors shared with the browser in `filelayer/tests/fixtures/`. Tests: `cargo test --manifest-path filelayer/Cargo.toml`
- `e2e/`: Playwright specs; `e2e/human/`: real Edge and Brave; `e2e/bench/`: speed; `e2e/fixtures.ts`: helpers
- `scripts/`: dev, stop, test runner, release, size report

## Commands
- Build: `npm run build` (also prints the size report)
- One-file web build: `npm run build:single` (`web/dist-single/index.html`, `web/vite/single.ts`; opens from disk)
- Budgets: `npm run budget` (builds; fails if initial JS, the room chunk or CSS is over, or the first screen takes 1 s or more)
- Lint and typecheck: `npm run lint`
- Unit tests: `npm test`; one file: `npx vitest run <name>`
- Rust tests (`net/`): `cargo test --manifest-path net/Cargo.toml`; one test: add its name; see the log: add `-- --nocapture`. Runs in `test:full -- base` (all but the two big transfers, which are stage `rust-big`) and CI
- Live Tor test (needs the internet, about a minute, ignored by default): `cargo test --manifest-path net/Cargo.toml --test tor -- --ignored --nocapture`
- Desktop Rust tests (offer and accept commands): `cargo test --manifest-path desktop/src-tauri/Cargo.toml --lib`
- Seal speed (one core, release settings): `cargo run --release --manifest-path net/Cargo.toml --example seal_bench`
- Native transfer speed (disk, QUIC alone, file to file on loopback): `npm run bench:native` (optional MiB, default 1024)
- LAN Boost page speed (Chromium and WebKit, 256 MiB each way, on loopback): `npm run bench:boost`; record it with `npm run bench:record -- boost`
- Idle CPU and RAM of the built Windows app, hidden in the tray: `npm run bench:idle -- <path to bloop-desktop.exe> [seconds]` (about 80 s; needs no other copy running)
- Quick check: `npm run test:quick` (unit + chromium, about 5 min); one spec: `npm run test:quick -- <name>`; rooms meet over the local Nostr relay
- Everything: `npm run test:full -- <stage>`, one stage per command, 10-minute command timeout. Stages: `base rust-big chromium-1 chromium-2 chromium-3 firefox-1 firefox-2 firefox-3 webkit real-msedge real-brave human human-2 bench`
- `npm run test:full` with no stage runs them all (about 45 min, too long for one command in a session)
- Run the app: `npm run dev` (phone on Wi-Fi: `npm run dev:phone`)
- Desktop build: `npx tauri build --config '{"bundle":{"createUpdaterArtifacts":false}}'` from `desktop/`

## Ports and cleanup
- Web app: 5173. Test Nostr relay and tracker: 7447, 7448. Test iroh relay (`net/examples/test_relay.rs`): 7449. `dev` takes the next free port if one is busy.
- `npm run stop`: ends this project's leftover dev servers and frees the ports
- `npm run clean:temp`: deletes `bloop-*` test folders in the OS temp folder

## Rules that are easy to miss
- Never run tests in the background. Every test command needs a timeout.
- Don't push, deploy or log in. Don't read `.dev.vars`.
- Every payload stays app-layer encrypted; the strict CSP stays; no third-party runtime scripts.
- Files under about 300 lines. Platform checks belong in `platform/`.

## Completion, accuracy, and efficiency rules
- Complete one item at a time cleanly: code, required tests, PROGRESS.md update, and git commit before starting the next item.
- Never mark an item done unless its required verification checks (`cargo test`, `npm test`, `npm run lint`, `npm run budget`, or scoped Playwright checks) pass. If blocked by a missing tool, OS target, or human decision, record exact evidence under `NEEDS HUMAN` or `[blocked]` and commit.
- Keep diffs focused to the active item, avoid re-running full multi-stage suites unless required by the item or a phase check, and read only the files needed for the current task.
