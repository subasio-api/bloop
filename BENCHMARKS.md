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

## native loopback, 1024 MiB (2026-12-13)

```
disk write (with sync)                           116 MB/s  (9.27 s)
disk read (likely from the OS cache)            5535 MB/s  (0.19 s)
QUIC alone, 1 stream(s), memory to memory        210 MB/s  (5.12 s)
QUIC alone, 4 stream(s), memory to memory        207 MB/s  (5.19 s)
QUIC alone, 4 connection(s), memory to memory     439 MB/s  (2.44 s)
file to file, 4 file(s), 1 connection(s)          64 MB/s  (16.88 s)
file to file, 4 file(s), 4 streams of 1 connection      49 MB/s  (22.13 s)
file to file, 4 file(s), 4 connection(s)          48 MB/s  (22.24 s)
file to file, 1 file(s), 1 connection(s)          71 MB/s  (15.10 s)
file to file, 1 file(s), 4 connection(s)          60 MB/s  (17.91 s)
```

## desktop app hidden in the tray, release build (npm run bench:idle) (2026-12-13)

```
idle CPU      0.068% of all cores (1.08% of one core), 61 s
idle memory   128 MiB in 8 processes (the app and WebView2)
```

## budgets, gzipped, and first screen (npm run budget) (2026-12-13)

```
ok   Initial JS    84.5 kB  (limit 100 kB)
ok   Room chunk    88.3 kB  (limit 90 kB)
ok   CSS           11.9 kB  (limit 25 kB)
     Opening a room downloads 189.0 kB beyond the first screen.
ok   First visit      406 ms  (slowest 457 ms, limit 1000 ms)
ok   Returning visit  100 ms  (slowest 7313 ms, limit 1000 ms)
```

## browser bench, Chromium on loopback (npm run bench) (2026-12-13)

```
direct, 200 MB: 12.5 MB/s (15.9 s, after 0.9 s to prepare)
  CPU, sender: 29.2 s (browser 2.1, renderer 14.3, GPU 3.5, network.mojom.NetworkService 9.3)
  CPU, receiver: 27.5 s (browser 1.8, renderer 13.8, GPU 3.0, network.mojom.NetworkService 8.8)
  peak memory, sender: page 278 MB, whole browser 770 MB
  peak memory, receiver: page 183 MB, whole browser 587 MB
direct, 100 files of 100 KB: 20.0 s (5.0 files/s)
  CPU, sender: 23.2 s (browser 1.5, renderer 15.6, GPU 5.2, network.mojom.NetworkService 0.7)
  CPU, receiver: 31.2 s (browser 1.9, renderer 23.4, GPU 5.1, network.mojom.NetworkService 0.7)
relay, 200 MB: 14.3 MB/s (14.0 s, after 0.9 s to prepare)
  CPU, sender: 26.1 s (browser 12.8, renderer 8.9, GPU 3.2, network.mojom.NetworkService 1.0)
  CPU, receiver: 23.7 s (browser 11.3, renderer 8.7, GPU 2.6, network.mojom.NetworkService 1.0)
  peak memory, sender: page 205 MB, whole browser 762 MB
  peak memory, receiver: page 163 MB, whole browser 606 MB
relay, 100 files of 100 KB: 20.1 s (5.0 files/s)
  CPU, sender: 23.7 s (browser 2.2, renderer 15.6, GPU 5.4)
  CPU, receiver: 31.7 s (browser 2.4, renderer 23.5, GPU 5.4)
raw: 1 connection(s) x 1 channel(s), 64 KB: 17.7 MB/s
raw: 1 connection(s) x 1 channel(s), 256 KB: 19.0 MB/s
raw: 1 connection(s) x 4 channel(s), 256 KB: 19.1 MB/s
raw: 4 connection(s) x 1 channel(s), 256 KB: 19.9 MB/s
```

## browser bench, Chromium on loopback (npm run bench) (2026-12-13)

```
direct, 200 MB: 12.2 MB/s (16.4 s, after 0.9 s to prepare)
  CPU, sender: 28.9 s (browser 2.1, renderer 13.6, GPU 3.5, network.mojom.NetworkService 9.4)
  CPU, receiver: 26.9 s (browser 1.9, renderer 12.8, GPU 3.1, network.mojom.NetworkService 9.0)
  peak memory, sender: page 269 MB, whole browser 767 MB
  peak memory, receiver: page 170 MB, whole browser 565 MB
direct, 100 files of 100 KB: 8.0 s (12.5 files/s)
  CPU, sender: 16.8 s (browser 1.5, renderer 11.7, GPU 2.8, network.mojom.NetworkService 0.7)
  CPU, receiver: 16.4 s (browser 1.3, renderer 11.1, GPU 3.2, network.mojom.NetworkService 0.7)
relay, 200 MB: 14.8 MB/s (13.5 s, after 1.0 s to prepare)
  CPU, sender: 25.3 s (browser 12.9, renderer 8.3, GPU 3.0, network.mojom.NetworkService 1.0)
  CPU, receiver: 22.8 s (browser 11.5, renderer 7.7, GPU 2.5, network.mojom.NetworkService 1.1)
  peak memory, sender: page 238 MB, whole browser 732 MB
  peak memory, receiver: page 202 MB, whole browser 631 MB
relay, 100 files of 100 KB: 8.3 s (12.1 files/s)
  CPU, sender: 17.4 s (browser 2.1, renderer 11.9, GPU 3.0)
  CPU, receiver: 16.8 s (browser 1.9, renderer 10.9, GPU 3.6)
raw: 1 connection(s) x 1 channel(s), 64 KB: 15.8 MB/s
raw: 1 connection(s) x 1 channel(s), 256 KB: 19.0 MB/s
raw: 1 connection(s) x 4 channel(s), 256 KB: 19.2 MB/s
raw: 4 connection(s) x 1 channel(s), 256 KB: 19.8 MB/s
```

## 100 small files, before and after item 31 (2026-12-13)

100 files of 100 KB picked at once, two tabs on this PC through the test relay (`npm run dev`, React in development mode, so slower than the built app), "ask first" off. Measured with a temporary spec (`record-bench.mjs` only drives Edge and Brave); Edge/Brave rows are from `npm run bench` before and after.

```
                         before                after
Chromium (two tabs)      14.5 s  (6.9 files/s)  7.7 s  (12.9 files/s)
Firefox  (two tabs)      66.8 s  (1.5 files/s)  11.2 s (8.9 files/s)
Edge to Brave, direct    20.0 s  (5.0 files/s)  8.0 s  (12.5 files/s)
Edge to Brave, relay     20.1 s  (5.0 files/s)  8.3 s  (12.1 files/s)
```

Causes, in the order they were found: (1) Firefox opens, closes and deletes a file in the browser file system in about 0.8 s each, however small (Chromium: 0.01 s), so files up to 8 MB (64 MB in all) now wait in the storage worker's memory (`platform/stores/small.ts`); (2) every card redrew on every change of anything (`useBloop()` with no selector in `usePersonOf` and eight screens), which cost 1.9 s of the receiver's 13 s in Chromium; (3) a file's offer held up every message behind it while it waited on storage (`transfer/control.ts`, now eight at once through `transfer/gate.ts`); (4) the storage estimate was asked for once per file (now once in 3 s). Large files did not change (12.2 MB/s direct, 14.8 MB/s relay).

## browser bench, Chromium on loopback (npm run bench) (2026-12-13)

```
direct, 200 MB: 9.7 MB/s (20.5 s, after 0.9 s to prepare)
  CPU, sender: 30.4 s (browser 2.4, renderer 14.0, GPU 4.3, network.mojom.NetworkService 9.5)
  CPU, receiver: 27.4 s (browser 1.9, renderer 13.0, GPU 3.4, network.mojom.NetworkService 8.9)
  peak memory, sender: page 261 MB, whole browser 768 MB
  peak memory, receiver: page 143 MB, whole browser 535 MB
direct, 100 files of 100 KB: 8.4 s (11.9 files/s)
  CPU, sender: 15.5 s (browser 1.3, renderer 11.6, GPU 1.8, network.mojom.NetworkService 0.7)
  CPU, receiver: 16.7 s (browser 1.3, renderer 11.2, GPU 3.5, network.mojom.NetworkService 0.7)
relay, 200 MB: 12.6 MB/s (15.9 s, after 0.9 s to prepare)
  CPU, sender: 25.3 s (browser 12.7, renderer 8.4, GPU 3.2, network.mojom.NetworkService 0.9)
  CPU, receiver: 22.6 s (browser 11.0, renderer 7.8, GPU 2.7, network.mojom.NetworkService 1.0)
  peak memory, sender: page 207 MB, whole browser 710 MB
  peak memory, receiver: page 214 MB, whole browser 640 MB
relay, 100 files of 100 KB: 8.7 s (11.5 files/s)
  CPU, sender: 17.6 s (browser 2.0, renderer 12.0, GPU 3.1)
  CPU, receiver: 17.3 s (browser 2.0, renderer 11.2, GPU 3.7)
raw: 1 connection(s) x 1 channel(s), 64 KB: 18.3 MB/s
raw: 1 connection(s) x 1 channel(s), 256 KB: 19.0 MB/s
raw: 1 connection(s) x 4 channel(s), 256 KB: 17.6 MB/s
raw: 4 connection(s) x 1 channel(s), 256 KB: 20.7 MB/s
```

## budgets, gzipped, and first screen (npm run budget) (2026-12-13)

```
ok   Initial JS    84.5 kB  (limit 100 kB)
ok   Room chunk    89.4 kB  (limit 90 kB)
ok   CSS           11.9 kB  (limit 25 kB)
     Opening a room downloads 191.2 kB beyond the first screen.
ok   First visit      417 ms  (slowest 459 ms, limit 1000 ms)
ok   Returning visit  99 ms  (slowest 2789 ms, limit 1000 ms)
```

## native loopback, 1024 MiB (2026-12-13)

```
disk write (with sync)                           105 MB/s  (10.19 s)
disk read (likely from the OS cache)            5912 MB/s  (0.18 s)
QUIC alone, 1 stream(s), memory to memory        143 MB/s  (7.49 s)
QUIC alone, 4 stream(s), memory to memory        157 MB/s  (6.84 s)
QUIC alone, 4 connection(s), memory to memory     406 MB/s  (2.65 s)
file to file, 4 file(s), 1 connection(s)          55 MB/s  (19.69 s)
file to file, 4 file(s), 4 streams of 1 connection      48 MB/s  (22.32 s)
file to file, 4 file(s), 4 connection(s)          53 MB/s  (20.44 s)
file to file, 1 file(s), 1 connection(s)          59 MB/s  (18.12 s)
file to file, 1 file(s), 4 connection(s)          58 MB/s  (18.54 s)
```

## desktop app hidden in the tray, release build (npm run bench:idle) (2026-12-13)

```
idle CPU      0.052% of all cores (0.83% of one core), 61 s
idle memory   142 MiB in 8 processes (the app and WebView2)
```

## H1 before: native loopback, 1024 MiB (2026-12-13)

```
disk write (with sync)                           116 MB/s  (9.28 s)
disk read (likely from the OS cache)            5614 MB/s  (0.19 s)
QUIC alone, 1 stream(s), memory to memory        193 MB/s  (5.58 s)
QUIC alone, 4 stream(s), memory to memory        199 MB/s  (5.39 s)
QUIC alone, 4 connection(s), memory to memory     429 MB/s  (2.50 s)
file to file, 4 file(s), 1 connection(s)          63 MB/s  (17.11 s)
file to file, 4 file(s), 4 streams of 1 connection      48 MB/s  (22.31 s)
file to file, 4 file(s), 4 connection(s)          50 MB/s  (21.57 s)
file to file, 1 file(s), 1 connection(s)          69 MB/s  (15.46 s)
file to file, 1 file(s), 4 connection(s)          60 MB/s  (17.83 s)
```

## browser bench, Chromium on loopback (npm run bench) (2026-12-13)

```
direct, 200 MB: 12.6 MB/s (15.8 s, after 1.4 s to prepare)
  CPU, sender: 30.2 s (browser 2.7, renderer 14.0, GPU 4.3, network.mojom.NetworkService 8.8)
  CPU, receiver: 25.7 s (browser 1.9, renderer 12.2, GPU 3.7, network.mojom.NetworkService 7.9)
  peak memory, sender: page 300 MB, whole browser 821 MB
  peak memory, receiver: page 202 MB, whole browser 625 MB
direct, 100 files of 100 KB: 7.4 s (13.5 files/s)
  CPU, sender: 15.3 s (browser 0.6, renderer 11.1, GPU 2.9, network.mojom.NetworkService 0.5)
  CPU, receiver: 14.0 s (browser 0.6, renderer 9.5, GPU 3.2)
relay, 200 MB: 20.3 MB/s (9.8 s, after 1.9 s to prepare)
  CPU, sender: 24.0 s (browser 11.6, renderer 8.5, GPU 3.0, network.mojom.NetworkService 0.8)
  CPU, receiver: 19.2 s (browser 9.1, renderer 6.8, GPU 2.4, network.mojom.NetworkService 0.7)
  peak memory, sender: page 292 MB, whole browser 801 MB
  peak memory, receiver: page 214 MB, whole browser 652 MB
relay, 100 files of 100 KB: 7.7 s (12.9 files/s)
  CPU, sender: 17.4 s (browser 2.2, renderer 11.6, GPU 3.1)
  CPU, receiver: 15.7 s (browser 1.7, renderer 10.2, GPU 3.4)
raw: 1 connection(s) x 1 channel(s), 64 KB: 18.5 MB/s
raw: 1 connection(s) x 1 channel(s), 256 KB: 20.8 MB/s
raw: 1 connection(s) x 4 channel(s), 256 KB: 20.0 MB/s
raw: 4 connection(s) x 1 channel(s), 256 KB: 20.5 MB/s
```

## H1 after: native loopback (Cubic, default windows; sync_data), 1024 MiB (2026-12-13)

```
disk write (with sync)                            98 MB/s  (11.00 s)
disk read (likely from the OS cache)            5402 MB/s  (0.20 s)
QUIC alone, 1 stream(s), memory to memory        139 MB/s  (7.74 s)
QUIC alone, 4 stream(s), memory to memory        145 MB/s  (7.41 s)
QUIC alone, 4 connection(s), memory to memory     396 MB/s  (2.71 s)
file to file, 4 file(s), 1 connection(s)          54 MB/s  (19.73 s)
file to file, 4 file(s), 4 streams of 1 connection      43 MB/s  (25.05 s)
file to file, 4 file(s), 4 connection(s)          39 MB/s  (27.19 s)
file to file, 1 file(s), 1 connection(s)          61 MB/s  (17.48 s)
file to file, 1 file(s), 4 connection(s)          55 MB/s  (19.40 s)
```

## browser bench, Chromium on loopback (npm run bench) (2026-12-13)

```
direct, 200 MB: 10.9 MB/s (18.4 s, after 0.9 s to prepare)
  CPU, sender: 27.6 s (browser 2.5, renderer 12.9, GPU 4.9, network.mojom.NetworkService 7.1)
  CPU, receiver: 26.2 s (browser 1.9, renderer 12.3, GPU 4.2, network.mojom.NetworkService 7.6)
  peak memory, sender: page 313 MB, whole browser 807 MB
  peak memory, receiver: page 179 MB, whole browser 565 MB
direct, 100 files of 100 KB: 7.6 s (13.2 files/s)
  CPU, sender: 16.3 s (browser 1.4, renderer 11.1, GPU 3.1, network.mojom.NetworkService 0.6)
  CPU, receiver: 16.6 s (browser 1.1, renderer 11.0, GPU 3.8, network.mojom.NetworkService 0.7)
relay, 200 MB: 15.5 MB/s (12.9 s, after 0.9 s to prepare)
  CPU, sender: 27.2 s (browser 13.2, renderer 9.2, GPU 3.7, network.mojom.NetworkService 1.1)
  CPU, receiver: 23.6 s (browser 11.6, renderer 7.8, GPU 3.0, network.mojom.NetworkService 1.0)
  peak memory, sender: page 218 MB, whole browser 736 MB
  peak memory, receiver: page 240 MB, whole browser 696 MB
relay, 100 files of 100 KB: 8.9 s (11.2 files/s)
  CPU, sender: 19.2 s (browser 2.2, renderer 13.1, GPU 3.6)
  CPU, receiver: 18.3 s (browser 1.9, renderer 11.8, GPU 4.1)
raw: 1 connection(s) x 1 channel(s), 64 KB: 18.8 MB/s
raw: 1 connection(s) x 1 channel(s), 256 KB: 20.8 MB/s
raw: 1 connection(s) x 4 channel(s), 256 KB: 20.7 MB/s
raw: 4 connection(s) x 1 channel(s), 256 KB: 20.6 MB/s
```

## browser bench, Chromium on loopback (npm run bench) (2026-12-13)

```
direct, 200 MB: 12.2 MB/s (16.4 s, after 0.9 s to prepare)
  CPU, sender: 24.3 s (browser 1.8, renderer 12.5, GPU 1.4, network.mojom.NetworkService 8.5)
  CPU, receiver: 23.8 s (browser 1.7, renderer 11.2, GPU 3.3, network.mojom.NetworkService 7.5)
  peak memory, sender: page 266 MB, whole browser 687 MB
  peak memory, receiver: page 203 MB, whole browser 598 MB
direct, 100 files of 100 KB: 7.5 s (13.3 files/s)
  CPU, sender: 16.4 s (browser 1.2, renderer 11.5, GPU 3.0, network.mojom.NetworkService 0.6)
  CPU, receiver: 14.5 s (browser 0.9, renderer 9.7, GPU 3.2, network.mojom.NetworkService 0.6)
relay, 200 MB: 14.2 MB/s (14.1 s, after 0.9 s to prepare)
  CPU, sender: 26.3 s (browser 12.6, renderer 9.0, GPU 3.6, network.mojom.NetworkService 1.0)
  CPU, receiver: 21.3 s (browser 9.8, renderer 7.4, GPU 3.0, network.mojom.NetworkService 1.0)
  peak memory, sender: page 219 MB, whole browser 728 MB
  peak memory, receiver: page 225 MB, whole browser 623 MB
relay, 100 files of 100 KB: 7.5 s (13.4 files/s)
  CPU, sender: 16.4 s (browser 1.9, renderer 11.2, GPU 2.9)
  CPU, receiver: 14.5 s (browser 1.4, renderer 9.6, GPU 3.2)
raw: 1 connection(s) x 1 channel(s), 64 KB: 19.1 MB/s
raw: 1 connection(s) x 1 channel(s), 256 KB: 20.4 MB/s
raw: 1 connection(s) x 4 channel(s), 256 KB: 20.6 MB/s
raw: 4 connection(s) x 1 channel(s), 256 KB: 22.7 MB/s
```

## browser bench, Chromium on loopback (npm run bench) (2026-12-13)

```
direct, 200 MB: 11.4 MB/s (17.5 s, after 0.9 s to prepare)
  CPU, sender: 29.5 s (browser 2.2, renderer 13.8, GPU 4.5, network.mojom.NetworkService 8.8)
  CPU, receiver: 25.3 s (browser 1.8, renderer 12.1, GPU 3.6, network.mojom.NetworkService 7.7)
  peak memory, sender: page 271 MB, whole browser 773 MB
  peak memory, receiver: page 192 MB, whole browser 596 MB
direct, 100 files of 100 KB: 7.4 s (13.5 files/s)
  CPU, sender: 15.7 s (browser 1.1, renderer 10.9, GPU 2.9, network.mojom.NetworkService 0.6)
  CPU, receiver: 14.7 s (browser 1.0, renderer 9.8, GPU 3.2, network.mojom.NetworkService 0.7)
relay, 200 MB: 15.3 MB/s (13.0 s, after 0.9 s to prepare)
  CPU, sender: 26.0 s (browser 12.3, renderer 8.7, GPU 3.7, network.mojom.NetworkService 0.9)
  CPU, receiver: 20.7 s (browser 9.7, renderer 7.2, GPU 2.9, network.mojom.NetworkService 0.9)
  peak memory, sender: page 255 MB, whole browser 770 MB
  peak memory, receiver: page 228 MB, whole browser 697 MB
relay, 100 files of 100 KB: 9.6 s (10.4 files/s)
  CPU, sender: 19.5 s (browser 2.4, renderer 13.2, GPU 3.5)
  CPU, receiver: 17.7 s (browser 2.0, renderer 11.4, GPU 3.8)
raw: 1 connection(s) x 1 channel(s), 64 KB: 20.1 MB/s
raw: 1 connection(s) x 1 channel(s), 256 KB: 20.9 MB/s
raw: 1 connection(s) x 4 channel(s), 256 KB: 18.7 MB/s
raw: 4 connection(s) x 1 channel(s), 256 KB: 18.6 MB/s
```

## LAN Boost page on loopback, Chromium and WebKit, no crypto.subtle (npm run bench:boost) (2026-12-14)

```
boost up    chromium 256 MiB  17.9 MB/s (page to computer, loopback, no crypto.subtle)
boost down  chromium 256 MiB  126.5 MB/s (computer to page, loopback, no crypto.subtle)
boost up    webkit   256 MiB  23.6 MB/s (page to computer, loopback, no crypto.subtle)
boost down  webkit   256 MiB  137.4 MB/s (computer to page, loopback, no crypto.subtle)
```
