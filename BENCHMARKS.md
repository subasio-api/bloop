# Benchmarks

Measured numbers, newest last. Loopback on one PC, so disk and CPU bound, not network.

## native loopback (item 11), 1024 MiB (2026-12-11)

```
disk write (with sync)                            93 MB/s  (11.49 s)
disk read (likely from the OS cache)            5622 MB/s  (0.19 s)
QUIC alone, 1 stream(s), memory to memory        146 MB/s  (7.34 s)
QUIC alone, 4 stream(s), memory to memory        156 MB/s  (6.88 s)
QUIC alone, 4 connection(s), memory to memory     409 MB/s  (2.62 s)
file to file, 4 file(s), 1 connection(s)          70 MB/s  (15.40 s)
file to file, 4 file(s), 4 streams of 1 connection      50 MB/s  (21.35 s)
file to file, 4 file(s), 4 connection(s)          47 MB/s  (22.85 s)
file to file, 1 file(s), 1 connection(s)          76 MB/s  (14.12 s)
file to file, 1 file(s), 4 connection(s)          61 MB/s  (17.52 s)
```

## cargo audit (item 11, 2026-12-11)

`cargo audit --deny warnings --file <lock>` with cargo-audit 0.23.0, 1641 advisories.

- `filelayer/Cargo.lock`: clean.
- `net/Cargo.lock`: **fails**: 3 vulnerabilities and 10 warnings.
  - `curve25519-dalek` 4.1.3, RUSTSEC-2026-0620 (AVX-512 scalar multiplication bug; fix needs >= 5.1.0). Comes in through `spake2` 0.4.0, our PAKE. Needs a spake2 or dalek move: a `[hard]` crypto item.
  - `crypto-bigint` 0.5.5, RUSTSEC-2026-0387 (timing variability; fix >= 0.7.6). Comes in through `elliptic-curve`, `ecdsa` and `k256`.
  - `rsa` 0.9.10, RUSTSEC-2023-0071 (Marvin attack; fix >= 0.10.0). Comes in through `ssh-key-fork-arti`, from Arti (Tor). Bloop does no RSA operations of its own.
  - Unmaintained: `bincode`, `chrono`, `humantime`, `paste`, `zbus_names`, `zvariant`, `zvariant_derive` (no fix exists). Yanked: `serde`, `serde_core`, `serde_derive` 1.0.229.
- Nothing was changed: these are crypto and Tor dependencies, not for a non-`[hard]` run.

## cargo audit (item 11b, 2026-12-11)

`npm run audit` (`scripts/audit.mjs`) runs `cargo audit --deny warnings` on both lockfiles: **passes**.

- Fixed: `k256` 0.13 → 0.14 (Nostr Schnorr signing), so the crypto-bigint Bloop builds is 0.7.12 (patched); yanked `serde`/`serde_core`/`serde_derive` 1.0.229 → 1.0.230.
- Written exceptions, each with its reason and when to drop it, in `net/audit.toml`: `curve25519-dalek` 4.1.3 (AVX-512 backend only, which 4.x builds only on nightly; Bloop builds on stable), `crypto-bigint` 0.5.5 and `bincode` (in the lockfile, never built), `rsa` 0.9.10 (private-key timing leak; Bloop holds no RSA private key, Arti 0.49 is latest), and the unmaintained `chrono`, `humantime`, `paste`, `zbus_names`, `zvariant`, `zvariant_derive` (no fixed version).

## Desktop installer sizes (item 12, 2026-12-11)

From the last desktop build (item 47, updater artifacts off): NSIS 6.2 MB, MSI 8.3 MB, under the 12 MB budget. These carry **no** Tor bridge helpers. Item 14 rebuilt (2026-12-11, updater artifacts off, no helpers): **MSI 12.58 MiB, NSIS 9.33 MiB** (the MSI is just over the 12 MB budget, which the owner decided must not block v1.0).

Bridge helpers (`lyrebird` for WebTunnel, `snowflake-client`) are not in the installer. The app looks for them beside the program and then in `<app data>/tor/helpers/` (`Helpers::in_dirs`); a missing one only skips its rung (plain Tor first, then whichever bridge has its helper). Size of the pair when added: not measured (no Go toolchain and no downloads in this run).

## 100 small files, Edge to Brave direct (item 16, 2026-12-11)

`npm run bench -- -g "direct, small files"`: 100 files of 100 KB picked at once, "ask first" on, offers accepted inside the page. Before: the bench never accepted, so it timed out; the first fixed run, then each change:

```
before (4 at once, every card animates its layout)   4.1 files/s  (24.7 s; receiver renderer 29.1 s CPU)
after (inbox cards slide up to 12, memoized)          5.0 files/s  (19.9 s; receiver renderer 21.3 s CPU)
```

Raising small files to 16 at once alone changed nothing (3.9 files/s): the cost was the page, not round trips. Runs vary by about 0.3 files/s.
