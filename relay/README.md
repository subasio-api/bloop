# Your own Bloop relay

**With Docker, start with [`deploy/self-hosted-relay/`](../deploy/self-hosted-relay/README.md)**: the same relay for a home
server, with a health check and a short guide. This page is for systemd, and for
how Bloop chooses between relays.

Shared public relays are slow (measured 0.05–0.12 MB/s). Bloop always tries a
direct route first. When there is none (a different network, mobile data,
campus Wi-Fi), it falls back to a relay. A Bloop built with your relay (step 2)
uses it as its **home relay**: the relay each device waits on to be reached.
It also tries your relay first when it dials another device. The order is:
direct paths, then your relay, then the public relays.

- **Fallback:** when Bloop starts, it waits up to 8 seconds for your relay.
  If your relay doesn't answer in that time (it is down, the network blocks
  it, or this device is not on its allowlist), Bloop waits on the public
  relays instead for now (see **Going back to your relay** below). This
  applies to desktop and phone alike.
  On the desktop, Settings → Relay says which one is in use. The phone web
  app shows one calm line only while it waits on the public relays instead of
  yours ("Your relay can’t be reached…"), and none while it is offline.
- **If your relay drops later (desktop):** when it stays unreachable for 45
  seconds, the desktop app moves to the public relays. It waits until no
  files are moving and nobody is being asked about a request; queued, paused
  and waiting transfers are saved and resume after the move.
- **If your relay drops later (phone):** the phone web app uses the same
  45-second rule. Its transfers are not saved across the move, so it waits
  until every transfer has ended and no request is waiting for an answer.
  Paired computers, history and received files not yet saved stay. If the
  move cannot start, the phone keeps working as it was and tries again 45
  seconds later.
- **Going back to your relay:** a device waiting on the public relays because
  your relay was not reached asks your relay again while it runs: first after
  1 minute, then twice as long after each unanswered ask, at most every 30
  minutes. Asking never disturbs the running connections. The desktop opens a
  short-lived connection with its own identity to your relay only (so your
  allowlist judges it as usual), which publishes no address and accepts
  nothing. The phone starts a second engine beside the running one. Once your
  relay answers and no files are moving and no request is waiting, the device
  moves back to it, the same way it moved away. Restarting Bloop or reopening
  the page still tries your relay first, as before. Not yet tried against a
  running relay.
- **Who can reach a device through your relay:** only devices on your relay's
  allowlist that were built with the same relay list. Bloop 0.4.2 and
  differently built devices don't know your relay. They still reach your
  device directly (same network, or a direct internet path), but not through
  a relay. The owner decided that versions older than the minimum supported
  release may lose this.
- Device codes still never name your relay, so 0.4.2 devices can read them
  and pairing works as before.

This folder prepares that relay. **Nothing here is deployed, bought or
turned on for you.**

## What the relay can and cannot see

- It forwards QUIC packets that are already end-to-end encrypted between two
  Bloop devices. It never holds a key, so it cannot read file contents, names,
  thumbnails or notes.
- It does see which device identities connect, their IP addresses and how much
  they send. Keep its logs short (see below).
- It stores nothing. If it goes down, Bloop falls back to the public relays.

## 1. Run the relay

Use the open-source `iroh-relay` server from the same release line as Bloop
(iroh 1.7). It is one binary.

1. Get a machine with a public IPv4 address and a DNS name, for example
   `relay.example.org`. A small VPS with fast unmetered bandwidth works, and so
   does an always-on home or campus computer with ports 80 and 443 forwarded.
2. Copy `iroh-relay.toml` to `/etc/bloop-relay/iroh-relay.toml` and change the
   hostname and contact address.
3. Put the identities that may use the relay in `[access] allowlist`. Strangers
   are then refused, so they cannot use up your bandwidth. A device's identity
   is the first part of its device code, before the first `@`. A desktop Bloop
   built with your relay (step 2) prepares this section for you: Settings →
   Relay → "Who may use your relay" lists that computer and every device saved
   on it, phones included, with a Copy button. Bloop never sends the list
   anywhere; you paste it into the file yourself and restart the relay. Copy it
   again after pairing a new device. Pairing itself uses a one-time identity
   that is not on the list, so it goes through the public relays.
   The relay cannot see which Bloop release a device runs, so this list is
   how the minimum supported release reaches it: a saved device known to run
   a release below the minimum (`MIN_PEER`) is left off and named in a
   `# Left out until it updates Bloop` comment under the list. Copy the list
   again after it updates. A device whose release is unknown (Bloop 0.4.2
   says none) stays on the list. Nothing removes a device you already pasted;
   edit the file yourself.
4. Install `bloop-relay.service` as a systemd unit, then run
   `systemctl enable --now bloop-relay`.
5. Health check: `curl -fsS https://relay.example.org/ping` returns 200.

Check the key names against `iroh-relay --help` for the version you install:
the config format can change between releases.

## 2. Point Bloop at it

**Desktop, without rebuilding:** Settings → Relay → type the address
(`https://relay.example.org`) and press **Save relay**. It replaces the relays
the build lists, is kept in this computer's settings, and survives updates.
Saving reconnects, so it is refused while files are moving or a request is
waiting. **Clear** goes back to the build's relays. Only one `https://`
address is accepted, never a shared public relay. No password or token is
stored: the relay admits devices by identity (its allowlist, step 1.3). Only
you set it on your own device; another device can never choose it for you.

**Phone:** open **Your relay** at the end of the phone page, type the same
address and press **Save relay**. The same rules and words as the desktop
apply, and the engine checks it again (it alone refuses shared public relays).
The address is kept in this browser's storage for the page's origin, and the
engine applies it before every start (`use_relay`). Saving starts the engine
again, so it is refused while files are moving or a request waits. Paired
computers, history and received files stay. **Clear** goes back to the build's
relays. A stored value the engine no longer accepts falls back to the build's
list instead of stopping the phone.

Every device that should meet through your relay needs the same address.

**Build-time list:** set `BLOOP_RELAYS` to a
comma-separated list of up to four `https://` addresses, both for the desktop
app and the phone web app:

```sh
BLOOP_RELAYS=https://relay.example.org npm run build
```

If the variable is unset, Bloop behaves as before and uses only the public
relays. Desktop and phone read the same list from `crates/protocol/src/routes.rs`.
Entries that are not `https://`, are repeated, or are already public relays are
skipped. A bad entry never stops Bloop from starting.

## 3. Keep it healthy

- **Updates:** update `iroh-relay` when Bloop moves to a new iroh release. Old
  and new versions may not talk to each other.
- **Limits:** the per-client rate limit in the config stops one device from
  using up the link. Raise it if your uplink is faster.
- **Logs:** `RUST_LOG=warn` in the unit keeps only problems. Do not turn on
  metrics or access logs that you will not read.
- **Firewall:** open TCP 80 (certificate renewal), TCP 443 and UDP 7842 (QUIC
  address discovery). Nothing else.

## What has not been tested

No relay was deployed for this change. The automated tests cover the relay
list, route naming, the allowlist text Settings prepares, the choice of home
(own, public, or fallback when yours was not reached) and how Settings words
each case, and the line the phone shows after falling back (on a stand-in
engine). They do not cover a live relay. Still unproven: that a device
really waits on your relay, that it falls back within 8 seconds, and the
`[access]` key names against a running `iroh-relay`. The rule for moving after
a drop (45 seconds, only when idle) is unit-tested; the move itself against a
relay that really goes down is not. Before calling it
fast, send 1 GB across it with direct routes blocked and record the speed in
`docs/audit/`.
