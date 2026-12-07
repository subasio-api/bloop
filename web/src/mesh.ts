import PartySocket from 'partysocket';
import { celebrate } from './lib/confetti.ts';
import { bloop } from './lib/sound.ts';
import { mentions } from './lib/mention.ts';
import { perf } from './lib/perf.ts';
import { addUnread, isAway, noteLine, showSystem, systemNote, wants } from './lib/notify.ts';
import type { NoteEvent } from './lib/notify.ts';
import { MAX_FAILS, type ClientMsg, type RoomCode, type ServerMsg } from '@bloop/shared';
import { SIGNAL_HOST, SIGNAL_HTTP, SIGNAL_WS_PROTOCOL, type Kind } from './lib/env.ts';
import {
  b64,
  open,
  openRaw,
  seal,
  sealRaw,
  sessionHash,
  signalKey,
  unb64,
  type Box,
} from './lib/crypto.ts';
import { sign, verify, type Identity } from './lib/identity.ts';
import {
  DATA_OVERHEAD,
  Opener,
  Sealer,
  Stream,
  appBase,
  deriveAppKey,
  deriveTransferKey,
  safetyFruits,
  safetyHash,
  safetyNumber,
  type StreamId,
} from './lib/appCrypto.ts';
import {
  decodeBundle,
  deflate,
  encodeBundle,
  inflate,
  packSdp,
  unpackSdp,
  type PackedSdp,
  type Relay,
} from './lib/offline.ts';
import { startPake } from './lib/pake.ts';
import { hashFile, storage } from './lib/storage.ts';
import { Incoming, chunkSize, chunks, displayName, type FileOffer } from './lib/transfer.ts';
import type { Device } from './lib/people.ts';
import {
  addTransferError,
  clearTransferError,
  patch,
  patchPeer,
  removePeer,
  trustNewKey,
  updateInbox,
  useBloop,
  type RoomError,
} from './store.ts';
import { linkDevices, LINK_PREFIX, parseLinkCode, senderName } from './lib/people.ts';
import { cleanDecor, type Decor } from './lib/decor.ts';
import { GameCtl, type GameMsg } from './lib/gameCtl.ts';
import { cleanName, effectiveExcluded, fullName, personName } from './lib/people.ts';
import { detailOf, type FailDetail, type Step } from './lib/debugInfo.ts';
import { definitelyTooBig } from './lib/storageFit.ts';
import { routeOf } from './lib/route.ts';
import { Direct } from './transport/direct.ts';
import type { Seat } from './transport/seat.ts';
import { Link, REROUTED, type RouteName } from './transport/link.ts';
import { RELAY_CHUNK, RelayChannel, openFrame, unwrap, wrap } from './lib/relayChannel.ts';
import { reasonFor, sayReason, type FailReason } from './lib/transferErrors.ts';
import { ConnectionLog, candidateKind, formatReport } from './transport/connectionLog.ts';

/** The only peer an offline pairing ever has. */
const OFFLINE_PEER = 'offline';
const textEnc = new TextEncoder();
const DIRECT_ONLY_BLOCKED =
  'A direct connection wasn’t possible, and “Direct only” is on, so bloop didn’t use a relay.';
/** False where WebRTC is missing, or when the test switch pretends it can't work (relay only). */
const hasWebRtc = () =>
  typeof RTCPeerConnection !== 'undefined' &&
  (globalThis as { __bloopForceRelay?: boolean }).__bloopForceRelay !== true;

/** Offline there is no trickle ICE: wait until every candidate is in the local description. */
function gathered(pc: RTCPeerConnection, timeout = 4000): Promise<void> {
  return new Promise((resolve) => {
    if (pc.iceGatheringState === 'complete') return resolve();
    const done = () => {
      clearTimeout(timer);
      pc.removeEventListener('icegatheringstatechange', check);
      resolve();
    };
    const check = () => pc.iceGatheringState === 'complete' && done();
    const timer = setTimeout(done, timeout);
    pc.addEventListener('icegatheringstatechange', check);
  });
}

async function openSdp(key: CryptoKey, box: Box) {
  const packed = JSON.parse(new TextDecoder().decode(await inflate(await openRaw(key, box))));
  return unpackSdp(packed as PackedSdp);
}

/** Sent peer to peer on the encrypted control channel; the server never sees these. */
type Ctrl =
  | { t: 'hi'; key: string; name: string; owner?: string; kind: Kind; sig: string }
  /** The person changed their name or this device's name in Settings. */
  | { t: 'name'; name: string; owner?: string }
  /** Hang up: because the sender only accepts direct connections, or doesn't trust this one. */
  | { t: 'bye'; why: 'direct-only' | 'rejected' }
  | { t: 'text'; id: string; body: string }
  | { t: 'chat'; id: string; body: string; at: number }
  | { t: 'typing' }
  /** "Link my device": proves the sender scanned this device's one-time code. Never sent to the server. */
  | { t: 'link'; nonce: string }
  | { t: 'linked' }
  /** "Request a file": a short note; the other person picks what (if anything) to send. */
  | { t: 'ask'; id: string; note: string }
  /** The host's room style (wallpaper, ring colour, stickers). */
  | { t: 'decor'; d: Decor }
  /** A minigame move, invite or result. */
  | { t: 'game'; g: GameMsg }
  | FileOffer
  /** `ks` names the attempt being answered, so a late answer can't be taken for a newer one. */
  | { t: 'accept'; id: string; offset: number; ks?: string }
  | { t: 'prog'; id: string; bytes: number }
  | { t: 'ok'; id: string }
  /** The receiver could not store the file; `reason` lets the sender explain why. */
  | { t: 'bad'; id: string; reason?: FailReason }
  /** The receiver asks the sender to send an offered file again. */
  | { t: 'retry'; id: string }
  /** The sender no longer has the file a receiver asked to retry. */
  | { t: 'nojob'; id: string }
  /** The receiver pauses or resumes a file that is still arriving; the sender holds its chunks while paused. */
  | { t: 'pause'; id: string; on: boolean }
  /** The sender cancels a file that is still being sent; the receiver drops the partial file. */
  | { t: 'abort'; id: string };

interface Job {
  offer: FileOffer;
  file: Blob;
}

/** A device that still hasn't answered after this long is shown with a Retry. */
export const STALL_MS = 20_000;
const HIGH_WATER = 4 * 1024 * 1024;
const LOW_WATER = 1024 * 1024;
const PROGRESS_STEP = 1024 * 1024;
const FALLBACK_ICE: RTCIceServer[] = [{ urls: 'stun:stun.cloudflare.com:3478' }];

export class Mesh {
  readonly myId: string;
  readonly log = new ConnectionLog();
  readonly iceServers: Promise<RTCIceServer[]>;
  private resolveIce!: (s: RTCIceServer[]) => void;
  private iceRequested = false;
  private socket?: PartySocket;
  private peers = new Map<string, Peer>();
  private present = new Set<string>();
  /** Peers that arrived after us: if they fail the code check, we report them. */
  private newcomers = new Set<string>();
  /** Newcomers whose arrival already made its sound. */
  private announced = new Set<string>();
  /** Host only: devices still waiting to be let in. */
  private pendingIds = new Set<string>();
  /** Joiners only: true until the host says yes. */
  private waiting = false;
  private fails = 0;
  private outbox = new Map<string, Job[]>();
  /** Every file offered this session, by offer id, so a receiver's Retry can ask for it again. */
  private sent = new Map<string, Job>();
  private busy = new Set<string>();
  /** Files being read and hashed before they can be queued. */
  private preparing = 0;
  private failWrite = false;
  private lastTyping = 0;
  private unwatch: () => void = () => {};
  private renameTimer?: ReturnType<typeof setTimeout>;
  private mode: 'create' | 'join' | 'rejoin';
  /** Set once the server confirms this device made the room: lets it approve and lock. */
  private hostToken?: string;
  /** Signaling ids of devices whose safety code the person said didn't match: never reconnect to them. */
  private blocked = new Set<string>();
  /** Minigames. Their messages only ever go over the encrypted data channel. */
  readonly games = new GameCtl({
    me: () => this.id.key,
    send: (keys, g) => {
      for (const p of this.connected()) if (keys.includes(p.device!.key)) p.send({ t: 'game', g });
    },
    connected: () => this.connected().map((p) => p.device!.key),
    name: (key) => {
      const s = useBloop.getState();
      const d = s.known[key];
      const group = s.groups.find((g) => g.members.includes(key));
      return group?.name ?? (d ? personName(d, s.renames) : 'Someone');
    },
  });

  constructor(
    readonly code: RoomCode,
    create: boolean,
    readonly id: Identity,
    /** This device's kind, and the name it goes by until the person types one. */
    private readonly plain: { name: string; kind: Kind },
    /** This tab's place in the room, kept across reloads. */
    private readonly seat: Seat,
    /** Pair over QR codes with no server: the host shows the first code, the guest makes the offer. */
    readonly offline?: 'host' | 'guest',
  ) {
    this.myId = seat.id;
    this.mode = create ? 'create' : 'join';
    this.unwatch = this.watchSettings();
    perf.joinStart();
    // Relay credentials need the token the room hands to its members; without one, fall back to public STUN.
    // Offline there is no server and no internet: local candidates only.
    this.iceServers = new Promise((resolve) => {
      this.resolveIce = resolve;
      if (offline) return resolve([]);
      setTimeout(() => resolve(FALLBACK_ICE), 15_000);
    });
    patch({
      status: 'connecting',
      error: undefined,
      code,
      me: { key: id.key, ...this.me },
      peers: {},
      inbox: [],
      chat: [],
      sending: {},
      transferErrors: [],
      joined: [],
      toast: undefined,
      host: false,
      locked: false,
      waiting: false,
      hostName: undefined,
      joinRequests: [],
      warning: undefined,
      keyChanged: {},
      roomDecor: undefined,
      decorating: false,
      game: undefined,
      gaming: false,
    });
    // Without WebRTC the relay still works; offline pairing has nothing but WebRTC.
    if (offline && typeof RTCPeerConnection === 'undefined') {
      this.fail('unsupported');
    } else if (offline) {
      patch({ status: 'open' });
      this.connect(OFFLINE_PEER);
    } else {
      this.socket = new PartySocket({
        host: SIGNAL_HOST,
        protocol: SIGNAL_WS_PROTOCOL,
        party: 'room',
        room: code.nameplate,
        id: this.myId,
        query: () => {
          const host = this.hostToken ?? this.seat.hostToken;
          return { mode: this.mode, ...(host ? { host } : {}) };
        },
      });
      this.socket.binaryType = 'arraybuffer';
      this.socket.addEventListener('open', () => this.log.add('signaling open'));
      this.socket.addEventListener('error', () => this.log.add('signaling error'));
      this.socket.addEventListener('message', (e) => {
        if (typeof e.data === 'string') this.onSignal(JSON.parse(e.data));
        else this.onFrame(new Uint8Array(e.data as ArrayBuffer));
      });
      this.socket.addEventListener('close', (e) => {
        this.log.add(`signaling closed (${e.code})`);
        if (useBloop.getState().status === 'open') patch({ status: 'connecting' });
      });
    }
  }

  /** How this device introduces itself to the others in the room. */
  get me(): { name: string; owner?: string; kind: Kind } {
    const s = useBloop.getState();
    const owner = cleanName(s.userName);
    return {
      name: cleanName(s.deviceName) ?? this.plain.name,
      kind: this.plain.kind,
      ...(owner ? { owner } : {}),
    };
  }

  /** Settings changed while in a room: apply them to the connections already open. */
  private watchSettings() {
    return useBloop.subscribe((s, prev) => {
      if (s.userName !== prev.userName || s.deviceName !== prev.deviceName) {
        patch({ me: { key: this.id.key, ...this.me } });
        // A name is typed letter by letter: tell the others once it settles.
        clearTimeout(this.renameTimer);
        this.renameTimer = setTimeout(() => {
          const { name, owner } = this.me;
          for (const p of this.connected()) p.send({ t: 'name', name, owner });
        }, 400);
      }
      if (s.directOnly && !prev.directOnly) this.dropRelayed();
      // A device we are hanging up on keeps its route until the goodbye has left.
      if (s.directOnly !== prev.directOnly)
        for (const p of this.peers.values()) if (!p.leaving) p.link.update();
    });
  }

  private dropRelayed() {
    const views = useBloop.getState().peers;
    for (const p of [...this.peers.values()]) {
      if (views[p.id]?.via !== 'relay') continue;
      patch({
        warning:
          '“Direct only” is on, so bloop disconnected a device it could only reach through a relay.',
      });
      this.hangUp(p, 'direct-only');
    }
  }

  /** The person pressed Retry while the server was unreachable. */
  reconnect() {
    this.socket?.reconnect();
  }

  signal(m: ClientMsg) {
    this.socket?.send(JSON.stringify(m));
  }
  /** Bytes still waiting to leave on the signaling socket. */
  get socketBacklog() {
    return this.socket?.bufferedAmount ?? 0;
  }
  /** One encrypted relay frame for a peer (ciphertext only). */
  signalFrame(to: string, frame: Uint8Array) {
    this.socket?.send(wrap(to, frame));
  }
  private onFrame(buf: Uint8Array) {
    const u = unwrap(buf);
    if (u) this.peers.get(u.peerId)?.onFrame(u.frame);
  }
  /** Plain text for "Copy debug info": how each connection is going, without anything secret. */
  report(): string {
    const { directOnly } = useBloop.getState();
    return formatReport({
      browser: navigator.userAgent,
      page: location.origin,
      signaling: this.offline
        ? 'offline pairing'
        : ['connecting', 'open', 'closing', 'closed'][this.socket?.readyState ?? 3],
      role: this.hostToken ? 'host' : 'guest',
      waiting: this.waiting,
      peers: [...this.peers.values()].map((p) => p.report(directOnly)),
      log: this.log.lines(),
    });
  }

  /** Offline: the next payload to show the other device (empty if nothing is waiting). */
  async offlineNext(): Promise<string> {
    const out = (await this.peers.get(OFFLINE_PEER)?.takeOut()) ?? [];
    return out.length ? encodeBundle(out) : '';
  }

  /** Offline: handles a payload scanned or pasted from the other device. Throws if it isn't one. */
  async offlineAccept(text: string): Promise<string> {
    const msgs = decodeBundle(text);
    if (!msgs.length) throw new Error('empty pairing code');
    let p = this.peers.get(OFFLINE_PEER) ?? this.connect(OFFLINE_PEER);
    // A fresh first message on a finished peer means the other side started over.
    if (msgs[0].k === 'pake' && p.pakeDone) p = this.connect(OFFLINE_PEER);
    for (const m of msgs) p.handle(m);
    return this.offlineNext();
  }

  private onSignal(m: ServerMsg) {
    // Relayed messages are logged by the peer they are for.
    if (m.t !== 'relay') {
      const about = m.t === 'error' ? m.code : 'id' in m ? m.id.slice(0, 8) : '';
      this.log.add(`server: ${m.t} ${about}`.trimEnd());
    }
    switch (m.t) {
      case 'ice-token':
        if (this.iceRequested) break;
        this.iceRequested = true;
        fetch(`${SIGNAL_HTTP}/ice`, { headers: { authorization: `Bearer ${m.token}` } })
          .then((r) => (r.ok ? r.json() : Promise.reject(new Error(String(r.status)))))
          .then(this.resolveIce, () => this.resolveIce(FALLBACK_ICE));
        break;
      case 'peers':
        // From now on a reconnect must not create a new room or fail on an empty one.
        this.mode = 'rejoin';
        patch({ status: 'open' });
        for (const id of m.pending ?? []) this.pendingIds.add(id);
        // After a dropped signaling connection a direct link may still be working: leave those alone.
        for (const p of [...this.peers.values()])
          if (!m.ids.includes(p.id) && !p.direct) this.gone(p, false);
        for (const id of m.ids) {
          if (this.peers.get(id)?.direct) this.present.add(id);
          else this.connect(id);
        }
        break;
      case 'pending':
        this.waiting = true;
        patch({ waiting: true });
        break;
      case 'approved':
        this.waiting = false;
        patch({ waiting: false });
        for (const p of [...this.peers.values()]) if (p.held) this.release(p);
        for (const id of m.ids) if (!this.peers.has(id)) this.connect(id);
        break;
      case 'host':
        this.hostToken = m.token;
        this.seat.keepHostToken(m.token);
        patch({ host: true });
        break;
      case 'lock':
        patch({ locked: m.on });
        break;
      case 'join':
        if (this.blocked.has(m.id)) return;
        this.newcomers.add(m.id);
        if (m.pending) this.pendingIds.add(m.id);
        if (this.fails >= MAX_FAILS) return; // someone kept guessing codes: stop letting new devices in
        if (!this.peers.get(m.id)?.connected) this.connect(m.id);
        break;
      case 'leave': {
        this.present.delete(m.id);
        this.pendingIds.delete(m.id);
        patch((s) => ({ joinRequests: s.joinRequests.filter((r) => r.id !== m.id) }));
        // A device whose signaling dropped can still be connected directly; keep it until WebRTC says otherwise.
        const p = this.peers.get(m.id);
        // But a game with them can't go on: the room says they left, which beats waiting for WebRTC to time out.
        if (p?.device) this.games.peerGone(p.device.key);
        // Without a direct link there is no way to reach it any more.
        if (p && !p.direct) this.gone(p, false);
        break;
      }
      case 'relay': {
        if (this.blocked.has(m.from)) break;
        const d = m.data as Relay;
        let p = this.peers.get(m.from);
        // A fresh PAKE message on a finished peer means the other side restarted the connection.
        if (!p || (d.k === 'pake' && p.pakeDone)) p = this.connect(m.from);
        p.handle(d);
        break;
      }
      case 'error':
        // Turned away: the host ignores this id from now on, so the next visit takes a new one.
        if (m.code === 'denied' || m.code === 'kicked') this.seat.forget();
        this.fail(m.code === 'kicked' ? 'wrong-code' : m.code);
    }
  }

  /** Is this device still in the room, as far as the server knows? */
  here(id: string) {
    return this.present.has(id);
  }

  private connect(id: string): Peer {
    this.present.add(id);
    this.peers.get(id)?.close();
    const p = new Peer(this, id);
    this.peers.set(id, p);
    patchPeer(id, {
      state: 'verifying',
      since: Date.now(),
      stalled: false,
      device: undefined,
      via: undefined,
      code: undefined,
    });
    return p;
  }

  private fail(error: RoomError) {
    patch({ status: 'error', error });
    this.leave();
  }

  leave() {
    this.unwatch();
    clearTimeout(this.renameTimer);
    this.socket?.close();
    for (const p of this.peers.values()) p.close();
    this.peers.clear();
  }

  /** Host only: stop (or resume) letting new devices into the room. */
  setLocked(on: boolean) {
    if (this.hostToken) this.signal({ t: 'lock', token: this.hostToken, on });
  }

  /** Is this connection on hold: we are waiting to be let in, or it is waiting for us (the host)? */
  holds(p: Peer): boolean {
    return this.waiting || this.pendingIds.has(p.id);
  }

  /** Called once a held device has proved who it is: the host sees it as a request; a joiner just waits. */
  hold(p: Peer) {
    p.note(this.waiting ? 'held: we are waiting to be let in' : 'held: asking the host to allow');
    p.held = true;
    patchPeer(p.id, { held: true });
    const d = p.device!;
    if (this.waiting) return patch({ hostName: d.owner ?? d.name });
    this.knock(p);
    patch((s) => ({
      joinRequests: [
        ...s.joinRequests.filter((r) => r.id !== p.id),
        { id: p.id, key: d.key, name: fullName(d), kind: d.kind },
      ],
    }));
    // Test-only: dev builds can be told to say yes to everyone, so tests that aren't about approval stay short.
    if (import.meta.env.DEV && localStorage.getItem('bloop-test-autoallow') === '1') this.allow(p.id);
  }

  /** Someone new arrived (not the people already here when we came in): one soft bloop. */
  private announce(p: Peer) {
    if (!this.newcomers.has(p.id) || this.announced.has(p.id)) return;
    this.announced.add(p.id);
    bloop('join');
  }

  /** Someone is at the door: one bloop, and a notification if the host is looking elsewhere. */
  private knock(p: Peer) {
    if (this.announced.has(p.id)) return;
    this.announced.add(p.id);
    bloop('join');
    this.alertMe('door', p.device!);
  }

  /** The held connection is cleared to go: it now looks and behaves like any other device. */
  private release(p: Peer) {
    if (!p.held) return;
    p.held = false;
    patchPeer(p.id, { held: false });
    p.finishHi();
    for (const m of p.deferred.splice(0)) void this.onCtrl(p, m);
  }

  /** Host only: let a waiting device in. */
  allow(id: string) {
    if (!this.hostToken || !this.pendingIds.has(id)) return;
    this.pendingIds.delete(id);
    this.log.add(`host allowed ${id.slice(0, 8)}`);
    patch((s) => ({ joinRequests: s.joinRequests.filter((r) => r.id !== id) }));
    this.signal({ t: 'approve', token: this.hostToken, id });
    const p = this.peers.get(id);
    if (p) this.release(p);
  }

  /** Host only: turn a waiting device away. It is disconnected and never meets the others. */
  deny(id: string) {
    if (!this.hostToken || !this.pendingIds.has(id)) return;
    this.pendingIds.delete(id);
    this.blocked.add(id);
    patch((s) => ({ joinRequests: s.joinRequests.filter((r) => r.id !== id) }));
    this.signal({ t: 'deny', token: this.hostToken, id });
    const p = this.peers.get(id);
    if (p) this.gone(p, false);
  }

  /** The person says this device's safety code doesn't match: disconnect it now and don't talk to it again. */
  reject(deviceKey: string) {
    const name = useBloop.getState().known[deviceKey]?.name ?? 'That device';
    for (const p of [...this.peers.values()]) {
      if (p.device?.key !== deviceKey) continue;
      this.blocked.add(p.id);
      this.hangUp(p, 'rejected');
    }
    patch((s) => ({
      verified: s.verified.filter((k) => k !== deviceKey),
      warning: `The safety codes didn’t match, so ${name} was disconnected. Someone may be listening in. Make a new room and share the code another way.`,
    }));
  }

  wrongCode(p: Peer) {
    if (this.newcomers.has(p.id)) {
      this.fails++;
      this.signal({ t: 'bad', id: p.id });
      this.gone(p, false);
    } else {
      this.fail('wrong-code');
    }
  }

  /** Tell the other side we are leaving it, take it off the screen, then close. */
  private hangUp(p: Peer, why: 'direct-only' | 'rejected') {
    p.send({ t: 'bye', why });
    p.mute();
    removePeer(p.id);
    // Give the goodbye a moment to leave before the connection closes.
    setTimeout(() => this.gone(p, false), 300);
  }

  gone(p: Peer, retry = true) {
    if (p.closed) return;
    p.note(retry ? 'dropped' : 'dropped for good');
    p.close();
    if (this.peers.get(p.id) === p) this.peers.delete(p.id);
    removePeer(p.id);
    if (p.device) {
      this.busy.delete(p.device.key);
      const key = p.device.key;
      if (!this.peerFor(key)) this.games.peerGone(key);
      patch((s) => {
        const { [key]: _, ...sending } = s.sending;
        return { sending };
      });
    }
    // Only one side restarts, so the two never race each other's handshakes.
    if (
      retry &&
      !this.offline &&
      p.initiator &&
      this.present.has(p.id) &&
      useBloop.getState().status !== 'error'
    ) {
      setTimeout(() => {
        if (!this.peers.has(p.id) && this.present.has(p.id)) this.connect(p.id);
      }, 1000);
    }
  }

  /** Test hook: the next incoming file chunk fails to store, as if this device's storage were full. */
  failNextWrite() {
    this.failWrite = true;
  }

  /** Test hook: drop connections (one, or all) as if the network failed, then start over. */
  drop(id?: string) {
    for (const p of [...this.peers.values()]) {
      if (id && p.id !== id) continue;
      this.gone(p, false);
      setTimeout(() => this.present.has(p.id) && this.connect(p.id), 1000);
    }
  }

  /** Test hook: every direct link dies, and the sessions have to carry on over the relay. */
  cutDirect() {
    for (const p of this.peers.values()) p.cutDirect();
  }

  /** The same device came back under a new signaling id: drop its old, dead connection (a ghost). */
  private dropGhosts(p: Peer) {
    for (const o of [...this.peers.values()]) {
      if (o === p || o.device?.key !== p.device!.key) continue;
      if (!this.present.has(o.id) || !o.up) this.gone(o, false);
    }
  }

  /** The person pressed Retry on a device that wouldn't connect: start that handshake over. */
  retryPeer(id: string) {
    if (this.present.has(id)) this.connect(id);
  }

  /**
   * A device with a new key but the same name as one the person verified, which is not here now: its key
   * changed (or someone is posing as it). Nothing is sent to it or accepted from it until it's re-verified.
   */
  private checkKeyChange(p: Peer) {
    const d = p.device!;
    const s = useBloop.getState();
    if (s.verified.includes(d.key) || s.keyChanged[d.key]) return;
    const norm = (n: string) => n.trim().toLowerCase();
    const old = s.verified.find(
      (k) =>
        k !== d.key &&
        s.verifiedNames[k] !== undefined &&
        norm(s.verifiedNames[k]) === norm(d.name) &&
        !this.peerFor(k),
    );
    if (!old) return;
    patch((st) => ({
      keyChanged: { ...st.keyChanged, [d.key]: old },
      warning: `${d.name}’s security key changed since you verified it, so bloop won’t send anything to it until you check its new safety code. Tap the lock on its card.`,
    }));
  }

  /** A verified device may be renamed: remember its latest name, which is how a changed key is spotted. */
  private keepVerifiedName(d: Device) {
    patch((s) =>
      s.verified.includes(d.key) && s.verifiedNames[d.key] !== d.name
        ? { verifiedNames: { ...s.verifiedNames, [d.key]: d.name } }
        : {},
    );
  }

  ready(p: Peer) {
    this.dropGhosts(p);
    this.checkKeyChange(p);
    this.keepVerifiedName(p.device!);
    const key = p.device!.key;
    patch((s) => ({
      joined: [...s.joined.filter((k) => k !== key), key],
      known: { ...s.known, [key]: p.device! },
    }));
    this.announce(p);
    this.pump(key);
    // The host's look reaches whoever just arrived (or came back) over the encrypted channel.
    if (useBloop.getState().host && !useBloop.getState().keyChanged[key])
      p.send({ t: 'decor', d: useBloop.getState().decor });
  }

  private linkNonce?: string;
  private linkingWith?: string;

  /** A fresh one-time code for "Link my device". Showing a new one cancels the old one. */
  linkOffer(): string {
    const hex = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) =>
      b.toString(16).padStart(2, '0'),
    ).join('');
    this.linkNonce = hex;
    return `${LINK_PREFIX}${this.id.key}.${hex}`;
  }

  /** Use the code shown on your other device. Returns false if it is not a code or that device is not here. */
  linkWith(text: string): boolean {
    const c = parseLinkCode(text);
    const p = c && this.connected().find((x) => x.device!.key === c.key);
    if (!c || !p) return false;
    this.linkingWith = c.key;
    p.send({ t: 'link', nonce: c.nonce });
    return true;
  }

  /** Ask these devices for a file. They get a card with "Choose files to send"; nothing is browsable. */
  requestFile(keys: string[], note: string) {
    const clean = note.trim().slice(0, 200);
    for (const p of this.connected())
      if (keys.includes(p.device!.key)) p.send({ t: 'ask', id: crypto.randomUUID(), note: clean });
  }

  /** Host only: change the room's look here and for everyone connected. */
  setDecor(d: Decor) {
    if (!useBloop.getState().host) return;
    const clean = cleanDecor(d);
    patch({ decor: clean });
    for (const p of this.connected()) p.send({ t: 'decor', d: clean });
  }

  /** Peers we may talk to: connected, and not a device whose key changed since it was verified. */
  private connected(): Peer[] {
    const { keyChanged } = useBloop.getState();
    return [...this.peers.values()].filter(
      (p) => p.connected && !p.held && !keyChanged[p.device!.key],
    );
  }

  private peerFor(key: string) {
    return this.connected().find((p) => p.device!.key === key);
  }

  targets(): string[] {
    const present = [...new Set(this.connected().map((p) => p.device!.key))];
    const excluded = effectiveExcluded(present, useBloop.getState().excluded);
    return present.filter((k) => !excluded.includes(k));
  }

  sendText(body: string, keys = this.targets()) {
    if (keys.length) patch({ sentOnce: true });
    const id = crypto.randomUUID();
    for (const p of this.connected())
      if (keys.includes(p.device!.key)) p.send({ t: 'text', id, body });
    patch((s) => ({ inbox: [{ id, from: this.id.key, at: Date.now(), text: body }, ...s.inbox] }));
  }

  chat(body: string) {
    const msg = { t: 'chat' as const, id: crypto.randomUUID(), body, at: Date.now() };
    for (const p of this.connected()) p.send(msg);
    patch((s) => ({ chat: [...s.chat, { id: msg.id, from: this.id.key, body, at: msg.at }] }));
  }

  typing() {
    if (Date.now() - this.lastTyping < 2000) return;
    this.lastTyping = Date.now();
    for (const p of this.connected()) p.send({ t: 'typing' });
  }

  async sendFiles(files: File[], keys = this.targets()) {
    if (keys.length) patch({ sentOnce: true });
    for (const file of files) {
      let hash: string;
      this.preparing++;
      try {
        hash = await hashFile(file);
      } catch (e) {
        const id = crypto.randomUUID();
        const why = reasonFor(e);
        addTransferError({
          id,
          dir: 'send',
          name: file.name,
          reason: sayReason(why === 'other' ? 'read' : why, 'send'),
          detail: detailOf(e, 'hash', file),
          retry: () => {
            clearTransferError(id, 'send');
            void this.sendFiles([file], keys);
          },
        });
        continue;
      } finally {
        this.preparing--;
      }
      const offer: FileOffer = {
        t: 'file',
        id: crypto.randomUUID(),
        name: file.name,
        size: file.size,
        mime: file.type,
        hash,
      };
      this.sent.set(offer.id, { offer, file });
      for (const k of keys) this.enqueue(k, { offer, file });
    }
  }

  /** A file is being prepared, or is on its way to a device that is here. */
  transferring(): boolean {
    return (
      this.preparing > 0 ||
      [...this.outbox].some(([key, jobs]) => jobs.length > 0 && this.peerFor(key) !== undefined)
    );
  }

  private enqueue(key: string, job: Job) {
    this.outbox.set(key, [...(this.outbox.get(key) ?? []), job]);
    void this.pump(key);
  }

  /** Sends queued files to one device, one at a time. A job stays queued until confirmed, so a reconnect resumes it. */
  private async pump(key: string) {
    const job = this.outbox.get(key)?.[0];
    const p = this.peerFor(key);
    if (!job || !p || this.busy.has(key)) return;
    this.busy.add(key);
    const startedAt = performance.now();
    // If the route changes under this attempt it starts again, from the last chunk the receiver stored.
    const epoch = p.link.epoch;
    const moved = () => p.link.epoch !== epoch;
    let rerouted = false;
    let failed = false;
    try {
      // Every attempt gets a fresh transfer key, so a resume never reuses a nonce.
      const attempt = await p.startSend(job.offer);
      p.offer(attempt);
      let accepted = await p.wait(job.offer.id, 'accept');
      // An answer to an earlier attempt, still on its way when the route changed: not ours.
      while (accepted.t === 'accept' && accepted.ks !== attempt.ks)
        accepted = await p.wait(job.offer.id, 'accept');
      let result = accepted;
      if (accepted.t === 'accept') {
        for await (const c of chunks(job.file, accepted.offset, p.chunkSize())) {
          if (p.closed) throw new Error('peer gone');
          if (p.aborted.has(job.offer.id)) break; // the sender cancelled this file
          if (p.hasEarly(job.offer.id, 'result')) break; // the receiver already gave up on this file
          while (
            p.paused.has(job.offer.id) &&
            !p.closed &&
            !moved() &&
            !p.hasEarly(job.offer.id, 'result')
          )
            await new Promise((r) => setTimeout(r, 100));
          if (p.aborted.has(job.offer.id) || p.hasEarly(job.offer.id, 'result')) break;
          if ((p.link.data?.bufferedAmount ?? 0) > HIGH_WATER) await p.drained();
          if (moved()) throw new Error(REROUTED);
          await p.sendChunk(c);
        }
        if (!p.aborted.has(job.offer.id)) result = await p.wait(job.offer.id, 'result');
      }
      this.outbox.get(key)!.shift();
      if (p.aborted.delete(job.offer.id)) {
        // The sender cancelled: not an error, so nothing is shown.
        failed = true;
        patch((s) => {
          const { [key]: _, ...sending } = s.sending;
          return { sending };
        });
      } else if (result.t === 'bad' && result.reason === 'cancelled') {
        // The receiver chose not to take this file: that's not an error, so nothing is shown.
        failed = true;
        patch((s) => {
          const { [key]: _, ...sending } = s.sending;
          return { sending };
        });
      } else if (result.t === 'bad') {
        failed = true;
        this.sendFailed(key, job, result.reason ?? 'other', {
          step: 'write',
          errorName: 'ReceiverReported',
          errorMessage: `the other device reported: ${result.reason ?? 'other'}`,
          size: job.offer.size,
          type: job.offer.mime || undefined,
        });
      } else {
        patch((s) => ({ sending: { ...s.sending, [key]: 1 } }));
        if (result.t === 'ok') {
          perf.transfer(job.offer.size, performance.now() - startedAt);
          bloop('finished');
          celebrate();
        }
        setTimeout(
          () =>
            patch((s) => {
              const { [key]: _, ...sending } = s.sending;
              return { sending };
            }),
          1200,
        );
      }
    } catch (e) {
      // Connection dropped: the job stays queued and resumes when the device reconnects.
      if (p.closed || /^(closed|peer gone)$/.test((e as Error)?.message ?? '')) return;
      if ((e as Error)?.message === REROUTED) rerouted = true;
      if (rerouted) return;
      // Anything else is a real failure (the file can't be read): say so instead of retrying forever.
      this.outbox.get(key)?.shift();
      failed = true;
      this.sendFailed(
        key,
        job,
        reasonFor(e) === 'other' ? 'read' : reasonFor(e),
        detailOf(e, 'read', job.file),
      );
    } finally {
      this.busy.delete(key);
      // The same job again, on the new route.
      if (rerouted) void this.pump(key);
    }
    // Bytes already in flight for a failed file must land (and be ignored) before the next offer starts.
    if (failed) await p.settle();
    void this.pump(key);
  }

  private sendFailed(key: string, job: Job, reason: FailReason, detail?: FailDetail) {
    const id = `${job.offer.id}:${key}`;
    patch((s) => {
      const { [key]: _, ...sending } = s.sending;
      return { sending };
    });
    addTransferError({
      id,
      dir: 'send',
      name: job.offer.name,
      reason: sayReason(reason, 'send'),
      detail,
      retry: () => {
        clearTransferError(id, 'send');
        this.enqueue(key, job);
      },
    });
  }

  /** The receiver's own Retry: ask the sender to offer the file again. */
  private retryReceive(key: string, id: string, name: string) {
    const p = this.peerFor(key);
    if (!p) {
      addTransferError({
        id,
        dir: 'receive',
        name,
        reason: 'that device isn’t connected any more. Ask them to send it again',
        retry: () => this.retryReceive(key, id, name),
      });
      return;
    }
    clearTransferError(id, 'receive');
    updateInbox(id, (i) => ({ ...i, file: { ...i.file!, received: 0, status: 'receiving' } }));
    p.send({ t: 'retry', id });
  }

  private offered = new Map<string, { p: Peer; m: FileOffer }>();

  /** Start taking a file: storage, quota check, then tell the sender to go ahead. */
  private async beginReceive(p: Peer, m: FileOffer) {
    const from = p.device!.key;
    // Named by this device, the sender and the transfer, so two tabs of one browser profile (which
    // share one OPFS) never touch each other's files, and sending the same file twice can't clash.
    const store = `${this.id.key.slice(0, 16)}-${from.slice(0, 16)}-${m.id}`;
    clearTransferError(m.id, 'receive');
    // The same file offered again (the route changed): let the last write land before reading the size.
    p.incoming = undefined;
    await p.flushWrites();
    const before = useBloop.getState().inbox.find((i) => i.id === m.id)?.file;
    if (before?.status === 'done') return p.send({ t: 'ok', id: m.id });
    p.incoming = new Incoming(m, storage, store);
    const file = {
      name: displayName(m.name),
      size: m.size,
      mime: m.mime,
      store,
      received: 0,
      status: 'receiving' as const,
      paused: before?.paused,
    };
    const show = () =>
      patch((s) =>
        s.inbox.some((i) => i.id === m.id)
          ? { inbox: s.inbox.map((i) => (i.id === m.id ? { ...i, file } : i)) }
          : { inbox: [{ id: m.id, from, at: Date.now(), file }, ...s.inbox] },
      );
    try {
      // Refuse up front, with a clear reason, a file the browser's storage can't hold.
      const q = await storage.quota().catch(() => null);
      if (q && definitelyTooBig(m.size, q.quota, q.usage)) {
        const err = new Error(
          `No space available: file is ${m.size} bytes, browser storage has ${q.quota - q.usage} left`,
        );
        err.name = 'QuotaExceededError';
        throw err;
      }
      await p.startReceive(m);
      p.lastProgress = await p.incoming.start();
    } catch (e) {
      show();
      this.receiveFailed(p, m, store, reasonFor(e), e, 'worker');
      return;
    }
    if (p.lastProgress) console.info(`bloop: resuming ${m.name} at ${p.lastProgress}`);
    file.received = p.lastProgress;
    show();
    p.send({ t: 'accept', id: m.id, offset: p.lastProgress, ks: m.ks });
    if (m.size === 0) await this.onChunk(p, new Uint8Array());
  }

  acceptOffer(id: string) {
    const o = this.offered.get(id);
    if (!o) return;
    this.offered.delete(id);
    void this.beginReceive(o.p, o.m);
  }

  /** The receiver says no: the sender gets a quiet "cancelled" and no byte moves. */
  declineOffer(id: string) {
    const o = this.offered.get(id);
    this.offered.delete(id);
    patch((s) => ({ inbox: s.inbox.filter((i) => i.id !== id) }));
    o?.p.send({ t: 'bad', id, reason: 'cancelled' });
  }

  /** Pause or resume a file that is still arriving. The sender holds its chunks until resumed. */
  setPaused(id: string, on: boolean) {
    const item = useBloop.getState().inbox.find((i) => i.id === id);
    if (!item?.file || item.file.status !== 'receiving') return;
    const p = this.peerFor(item.from);
    if (!p) return;
    updateInbox(id, (i) => ({ ...i, file: { ...i.file!, paused: on } }));
    p.send({ t: 'pause', id, on });
  }

  /** The sender's own Cancel on the file currently going to this device: stop, and tell the receiver to drop it. */
  cancelSend(key: string) {
    const job = this.outbox.get(key)?.[0];
    const p = this.peerFor(key);
    if (!job || !p) return;
    p.aborted.add(job.offer.id);
    p.send({ t: 'abort', id: job.offer.id });
  }

  /** The receiver's own Cancel on a file that is still arriving: stop, delete the partial file, tell the sender. */
  cancelReceive(id: string) {
    const item = useBloop.getState().inbox.find((i) => i.id === id);
    const f = item?.file;
    if (!item || !f || f.status !== 'receiving') return;
    const p = this.peerFor(item.from);
    if (p?.incoming?.offer.id === id) p.incoming = undefined;
    void storage.remove(f.store).catch(() => {});
    clearTransferError(id, 'receive');
    patch((s) => ({ inbox: s.inbox.filter((i) => i.id !== id) }));
    p?.send({ t: 'bad', id, reason: 'cancelled' });
  }

  private receiveFailed(
    p: Peer,
    offer: FileOffer,
    store: string,
    reason: FailReason,
    cause?: unknown,
    step: Step = 'write',
  ) {
    p.incoming = undefined;
    void storage.remove(store).catch(() => {});
    p.send({ t: 'bad', id: offer.id, reason });
    const key = p.device?.key;
    updateInbox(offer.id, (i) => (i.file ? { ...i, file: { ...i.file, status: 'bad' } } : i));
    addTransferError({
      id: offer.id,
      dir: 'receive',
      name: offer.name,
      reason: sayReason(reason, 'receive'),
      detail: detailOf(cause ?? new Error(`transfer failed: ${reason}`), step, {
        size: offer.size,
        type: offer.mime,
      }),
      retry: () => key && this.retryReceive(key, offer.id, offer.name),
    });
  }

  /** Something was sent your way: an in-app popup, and a system notification if you're away. */
  private alertMe(e: NoteEvent, device: Device, detail?: string) {
    const { notifyLevel, discreet, groups, renames } = useBloop.getState();
    if (!wants(e, notifyLevel)) return;
    const who = senderName(device, groups, renames);
    const tab = e === 'chat' || e === 'mention' ? 'chat' : 'files';
    // Someone at the door already has the Allow banner on screen: no popup on top of it.
    if (e !== 'door')
      patch((s) => ({ toast: { id: (s.toast?.id ?? 0) + 1, text: noteLine(e, who), tab } }));
    if (!isAway()) return;
    addUnread();
    void showSystem(systemNote(e, who, detail, discreet));
  }

  async onCtrl(p: Peer, m: Ctrl) {
    if (m.t === 'hi') return p.verifyHi(m);
    if (!p.device) return;
    if (p.held) {
      // The host's first messages can beat the server's "you're in": keep them. A host ignores
      // everything from a device it hasn't let in.
      if (this.waiting && p.deferred.length < 100) p.deferred.push(m);
      return;
    }
    const from = p.device.key;
    // A device whose key changed since it was verified is ignored until the person re-verifies it.
    if (useBloop.getState().keyChanged[from]) return;
    switch (m.t) {
      case 'name': {
        const name = cleanName(m.name);
        if (!name) break;
        const device: Device = { key: from, name, kind: p.device.kind, owner: cleanName(m.owner) };
        p.device = device;
        patchPeer(p.id, { device });
        patch((s) => ({ known: { ...s.known, [from]: device } }));
        this.keepVerifiedName(device);
        break;
      }
      case 'bye':
        if (m.why === 'direct-only')
          patch({
            warning: `${fullName(p.device)} only accepts direct connections, so bloop disconnected it.`,
          });
        this.gone(p, false);
        break;
      case 'text':
        patch((s) => ({ inbox: [{ id: m.id, from, at: Date.now(), text: m.body }, ...s.inbox] }));
        bloop('text');
        this.alertMe('text', p.device);
        break;
      case 'chat':
        patch((s) => {
          const { [from]: _, ...typing } = s.typing;
          return { chat: [...s.chat, { id: m.id, from, body: m.body, at: m.at }], typing };
        });
        {
          const mine = [this.me.name, this.me.owner ?? ''];
          const kind = mine.some((n) => mentions(String(m.body), n)) ? 'mention' : 'chat';
          bloop(kind);
          this.alertMe(kind, p.device, String(m.body));
        }
        break;
      case 'ask':
        if (typeof m.note !== 'string' || typeof m.id !== 'string') break;
        patch((s) => ({
          inbox: [{ id: m.id, from, at: Date.now(), ask: { note: m.note.slice(0, 200) } }, ...s.inbox],
        }));
        bloop('request');
        this.alertMe('request', p.device, m.note.slice(0, 200) || undefined);
        break;
      case 'link':
        // Only the device that showed the code, and only once.
        if (this.linkNonce && m.nonce === this.linkNonce) {
          this.linkNonce = undefined;
          patch((s) => ({ groups: linkDevices(s.groups, this.id.key, from) }));
          p.send({ t: 'linked' });
        }
        break;
      case 'linked':
        if (this.linkingWith === from) {
          this.linkingWith = undefined;
          patch((s) => ({ groups: linkDevices(s.groups, this.id.key, from) }));
        }
        break;
      case 'decor':
        // The host decides the look; our own saved style is only used when we host.
        if (!useBloop.getState().host) patch({ roomDecor: cleanDecor(m.d) });
        break;
      case 'game':
        this.games.onMsg(from, m.g);
        break;
      case 'typing':
        patch((s) => ({ typing: { ...s.typing, [from]: Date.now() } }));
        break;
      case 'file': {
        const st = useBloop.getState();
        const seen = st.inbox.find((i) => i.id === m.id && i.from === from)?.file;
        // Offered again after a route change: it was already accepted, so carry on.
        const accepted = seen?.status === 'receiving' || seen?.status === 'done';
        if (accepted || !st.askFirst || (st.autoAcceptVerified && st.verified.includes(from))) {
          await this.beginReceive(p, m);
          break;
        }
        // Ask first: the receiver sees the name and size and picks. Nothing is stored or sent until Accept.
        this.offered.set(m.id, { p, m });
        const file = {
          name: displayName(m.name),
          size: m.size,
          mime: m.mime,
          store: '',
          received: 0,
          status: 'offered' as const,
        };
        patch((s) =>
          s.inbox.some((i) => i.id === m.id)
            ? { inbox: s.inbox.map((i) => (i.id === m.id ? { ...i, file } : i)) }
            : { inbox: [{ id: m.id, from, at: Date.now(), file }, ...s.inbox] },
        );
        if (seen?.status === 'offered') break;
        bloop('file');
        this.alertMe('file', p.device, file.name);
        break;
      }
      case 'retry': {
        const job = this.sent.get(m.id);
        if (!job) {
          p.send({ t: 'nojob', id: m.id });
          break;
        }
        clearTransferError(`${m.id}:${from}`, 'send');
        this.enqueue(from, job);
        break;
      }
      case 'abort': {
        const item = useBloop.getState().inbox.find((i) => i.id === m.id);
        if (!item?.file || item.file.status === 'done') break;
        if (p.incoming?.offer.id === m.id) p.incoming = undefined;
        void storage.remove(item.file.store).catch(() => {});
        clearTransferError(m.id, 'receive');
        patch((s) => ({ inbox: s.inbox.filter((i) => i.id !== m.id) }));
        break;
      }
      case 'pause':
        if (m.on) p.paused.add(m.id);
        else p.paused.delete(m.id);
        break;
      case 'nojob': {
        const item = useBloop.getState().inbox.find((i) => i.id === m.id);
        if (!item?.file) break;
        const { name } = item.file;
        updateInbox(m.id, (i) => ({ ...i, file: { ...i.file!, status: 'bad' } }));
        addTransferError({
          id: m.id,
          dir: 'receive',
          name,
          reason: 'that device no longer has the file. Ask them to send it again',
          retry: () => this.retryReceive(from, m.id, name),
        });
        break;
      }
      case 'prog':
        patch((s) => ({
          sending: {
            ...s.sending,
            [from]: m.bytes / Math.max(1, this.outbox.get(from)?.[0]?.offer.size ?? 1),
          },
        }));
        break;
      case 'accept':
        p.resolve(m.id, 'accept', m);
        break;
      case 'ok':
      case 'bad':
        p.resolve(m.id, 'result', m);
        break;
    }
  }

  /** After re-checking the safety code of a device whose key changed: talk to it again. */
  trust(deviceKey: string, name: string) {
    trustNewKey(deviceKey, name);
    void this.pump(deviceKey);
  }

  /** A data frame failed its integrity check: the file can't be trusted. */
  chunkBad(p: Peer) {
    const inc = p.incoming;
    if (inc) this.receiveFailed(p, inc.offer, inc.store, 'damaged');
  }

  async onChunk(p: Peer, chunk: Uint8Array) {
    const inc = p.incoming;
    if (!inc) return;
    let r: Awaited<ReturnType<Incoming['push']>>;
    try {
      if (this.failWrite) {
        this.failWrite = false;
        throw new DOMException('Test: storage is full', 'QuotaExceededError');
      }
      r = await inc.push(chunk);
    } catch (e) {
      return this.receiveFailed(p, inc.offer, inc.store, reasonFor(e), e, 'write');
    }
    const id = inc.offer.id;
    if (r === 'bad') return this.receiveFailed(p, inc.offer, inc.store, 'damaged');
    if (r === 'more') {
      if (inc.received - p.lastProgress >= PROGRESS_STEP) {
        p.lastProgress = inc.received;
        p.send({ t: 'prog', id, bytes: inc.received });
        updateInbox(id, (i) => ({ ...i, file: { ...i.file!, received: inc.received } }));
      }
      return;
    }
    p.incoming = undefined;
    p.send({ t: 'ok', id });
    updateInbox(id, (i) => ({
      ...i,
      file: { ...i.file!, received: inc.offer.size, status: 'done' },
    }));
    bloop('file');
    celebrate();
    if (p.device) this.alertMe('file', p.device, displayName(inc.offer.name));
  }
}

class Peer {
  readonly initiator: boolean;
  pakeDone = false;
  connected = false;
  closed = false;
  device?: Device;
  /** The routes to this device: the encrypted relay, and a direct link when there is one. */
  readonly link: Link;
  private webrtc?: Direct;
  /** Control messages that arrived while we were still waiting to be let in. */
  deferred: Ctrl[] = [];
  incoming?: Incoming;
  lastProgress = 0;
  /** Waiting for the host's OK (see Mesh.hold): nothing is shown, sent or accepted yet. */
  held = false;
  private relayCh: RelayChannel[] = [];
  private pake?: Awaited<ReturnType<typeof startPake>>;
  private pakeKey?: Uint8Array;
  private key?: CryptoKey;
  /** HKDF base from the PAKE key: app keys and per-transfer keys come from it. */
  private base?: CryptoKey;
  private hiTx?: Sealer;
  private hiRx?: Opener;
  private tx?: Sealer;
  private rx?: Opener;
  private xferTx?: { tag: Uint8Array; s: Sealer };
  private xferRx?: { tag: Uint8Array; o: Opener };
  private ctrlTail: Promise<unknown> = Promise.resolve();
  private hash?: Uint8Array;
  /** The other side's candidates that arrived before there was a connection to give them to. */
  private iceQueue: RTCIceCandidateInit[] = [];
  private localKinds: string[] = [];
  private remoteKinds: string[] = [];
  private pair?: string;
  private chain: Promise<unknown> = Promise.resolve();
  private writes: Promise<unknown> = Promise.resolve();
  private onClose = new Set<() => void>();
  private waiters = new Map<string, { resolve: (m: Ctrl) => void; reject: (e: Error) => void }>();

  constructor(
    private mesh: Mesh,
    readonly id: string,
  ) {
    // Offline, the guest makes the offer so the whole pairing takes three codes, not four.
    this.initiator = mesh.offline ? mesh.offline === 'guest' : mesh.myId < id;
    this.link = new Link(
      () => this.canRelay(),
      (route) => this.onRoute(route),
    );
    if (!mesh.offline) this.armStall();
    this.run(async () => {
      const pair = mesh.offline ? 'offline' : [mesh.myId, id].sort().join(':');
      this.pake = await startPake(mesh.code.password, `bloop/v1/${mesh.code.nameplate}/${pair}`);
      this.relay({ k: 'pake', m: b64(this.pake.message()) });
    });
  }

  note(event: string) {
    this.mesh.log.add(`peer ${this.id.slice(0, 8)}: ${event}`);
  }

  report(directOnly: boolean) {
    const pc = this.webrtc?.pc;
    return {
      id: this.id.slice(0, 8),
      state: this.connected ? 'connected' : this.pakeDone ? 'connecting' : 'checking the code',
      initiator: this.initiator,
      held: this.held,
      pc: pc && {
        connection: pc.connectionState,
        ice: pc.iceConnectionState,
        gathering: pc.iceGatheringState,
        dtls: pc.sctp?.transport.state ?? 'none',
      },
      local: this.localKinds,
      remote: this.remoteKinds,
      pair: this.pair,
      relay:
        this.link.route === 'relay'
          ? 'in use'
          : directOnly
            ? 'not allowed: “Direct only” is on'
            : this.link.hasRelay
              ? 'standing by'
              : 'not started',
    };
  }

  /** Direction bits for nonces: the initiator is 0, the other side 1. */
  private get dir(): 0 | 1 {
    return this.initiator ? 0 : 1;
  }
  private get other(): 0 | 1 {
    return this.initiator ? 1 : 0;
  }

  /** Offline: messages waiting to be shown to the other device as a code. */
  private outbound: Relay[] = [];
  async takeOut(): Promise<Relay[]> {
    await this.chain;
    return this.outbound.splice(0);
  }

  /** Handles everything for this peer in order, one step at a time. */
  private run(f: () => unknown) {
    this.chain = this.chain
      .then(() => (this.closed ? undefined : f()))
      .catch((e) => console.warn('bloop peer', String(e)));
  }

  handle(d: Relay) {
    this.run(() => this.onRelay(d));
  }

  private relay(data: Relay) {
    if (this.mesh.offline) this.outbound.push(data);
    else this.mesh.signal({ t: 'relay', to: this.id, data });
  }

  /** Sends our local description. Offline it carries every candidate, compressed before it is encrypted. */
  private async sendSdp(pc: RTCPeerConnection) {
    if (!this.mesh.offline) {
      this.relay({ k: 'sdp', box: await seal(this.key!, pc.localDescription) });
      return;
    }
    await gathered(pc);
    const packed = textEnc.encode(JSON.stringify(packSdp(pc.localDescription!)));
    this.relay({ k: 'sdp', z: 1, box: await sealRaw(this.key!, await deflate(packed)) });
  }

  private async onRelay(d: Relay) {
    if (d.k === 'pake') {
      this.pakeKey = new Uint8Array(this.pake!.finish(unb64(d.m)));
      this.pake!.free();
      this.pakeDone = true;
      this.note('key exchange done');
      this.key = await signalKey(this.pakeKey);
      this.base = await appBase(this.pakeKey);
      // The first message each way (who we are) is sealed with the room key; everything after, with the app key.
      this.hiTx = new Sealer(this.key, this.dir, Stream.hi);
      this.hiRx = new Opener(this.key, this.other, Stream.hi);
      this.relay({ k: 'hello', box: await seal(this.key, 'bloop') });
      // No round trip to wait for offline: the offer travels in the same code as our PAKE message.
      if (this.mesh.offline && this.initiator) await (await this.makeDirect()).offer();
      return;
    }
    if (!this.key) return;
    if (d.k === 'hello') {
      // The only check that counts as a wrong code: later boxes may be stale leftovers from a restart.
      if (
        !(await open(this.key, d.box).then(
          () => true,
          () => false,
        ))
      )
        return this.mesh.wrongCode(this);
      patchPeer(this.id, { state: 'connecting' });
      return this.start();
    }
    const value = await (
      d.k === 'sdp' && d.z
        ? (openSdp(this.key, d.box) as Promise<RTCSessionDescriptionInit & RTCIceCandidateInit>)
        : open<RTCSessionDescriptionInit & RTCIceCandidateInit>(this.key, d.box)
    ).catch(() => null);
    if (!value || !hasWebRtc()) return;
    if (d.k === 'sdp') {
      this.note(`got ${value.type}`);
      await (this.webrtc ?? (await this.makeDirect())).accept(value);
    } else if (value.candidate) {
      this.remoteKinds.push(candidateKind(value.candidate));
      if (this.webrtc) await this.webrtc.addCandidate(value);
      else this.iceQueue.push(value);
    }
  }

  /** Both sides know the room code: talk through the relay now, and look for a direct path. */
  private start() {
    if (this.mesh.offline) return;
    if (this.canRelay()) this.openRelay();
    else if (!hasWebRtc()) {
      patch({ warning: DIRECT_ONLY_BLOCKED });
      return this.mesh.gone(this, false);
    }
    this.sayHi();
    // Not awaited: fetching ICE servers must not hold up what arrives through the relay.
    if (hasWebRtc() && this.initiator)
      void this.makeDirect()
        .then((d) => d.offer())
        .catch((e) => this.note(`no direct link: ${String(e)}`));
  }

  private async makeDirect() {
    const servers = await this.mesh.iceServers;
    // "Direct only": never even ask a TURN relay for a path.
    const iceServers = useBloop.getState().directOnly
      ? servers.filter((s) => ![s.urls].flat().some((u) => /^turns?:/i.test(u)))
      : servers;
    if (this.closed) throw new Error('closed');
    const direct = (this.webrtc = new Direct(
      iceServers,
      {
        offers: this.initiator,
        sendSdp: (pc) => this.sendSdp(pc),
        sendCandidate: (c) => {
          this.localKinds.push(candidateKind(c.candidate));
          // Offline the candidates travel inside the description.
          if (this.mesh.offline) return;
          void seal(this.key!, c.toJSON()).then((box) => this.relay({ k: 'ice', box }));
        },
        onUp: (pipes) => !this.closed && this.link.setDirect(pipes),
        onDown: (lost) => this.onDirectDown(lost),
        onCtrl: (wire) => this.run(() => this.onCtrlWire(wire)),
        onData: (bytes) => this.onDataWire(bytes),
        note: (e) => this.note(e),
      },
      !this.mesh.offline,
    ));
    // Offline there is no relay: the hello waits in the link until the channels open.
    if (this.mesh.offline) this.sayHi();
    for (const c of this.iceQueue.splice(0)) await direct.addCandidate(c);
    return direct;
  }

  /** Is a relayed connection allowed? Not when the person chose "Direct only". */
  private canRelay() {
    return !this.mesh.offline && !useBloop.getState().directOnly;
  }

  /** The same two channels through the room server, every frame sealed before it leaves. */
  private openRelay() {
    const put = (f: Uint8Array) => this.mesh.signalFrame(this.id, f);
    const backlog = () => this.mesh.socketBacklog;
    const ctrl = new RelayChannel(0, put, () => this.key!, backlog);
    const data = new RelayChannel(1, put, () => this.key!, backlog);
    data.bufferedAmountLowThreshold = LOW_WATER;
    this.relayCh = [ctrl, data];
    ctrl.onmessage = (e) => this.run(() => this.onCtrlWire(e.data));
    data.onmessage = (e) => this.onDataWire(e.data);
    this.link.setRelay({ ctrl, data });
  }

  /** The session moved: show the new route, and let transfers start again on it. */
  private onRoute(route: RouteName | undefined) {
    this.note(`route: ${route ?? 'none'}`);
    for (const f of [...this.rerouted]) f();
    if (route === 'direct') void this.updateVia();
    else if (route === 'relay') patchPeer(this.id, { via: 'relay' });
  }

  /** No direct path, for now or for good. Without the relay to fall back on, that ends the connection. */
  private onDirectDown(lost: boolean) {
    if (this.closed || (this.link.hasRelay && this.mesh.here(this.id))) return;
    const pc = this.webrtc!.pc;
    if (!lost && pc.connectionState === 'disconnected') {
      this.timers.push(
        setTimeout(() => pc.connectionState !== 'connected' && this.mesh.gone(this), 8000),
      );
      return;
    }
    if (!this.connected && useBloop.getState().directOnly) patch({ warning: DIRECT_ONLY_BLOCKED });
    this.mesh.gone(this);
  }

  /** An incoming relay frame: ciphertext in, the right channel's message out. Tampered frames are dropped. */
  onFrame(frame: Uint8Array) {
    this.run(async () => {
      if (!this.key || !this.canRelay()) return;
      const f = await openFrame(this.key, frame).catch(() => null);
      if (!f) return;
      this.relayCh[f.ch]?.receive(f.bytes);
    });
  }

  /** A direct link that is working now. */
  get direct() {
    return this.link.route === 'direct';
  }

  get up() {
    return !this.closed && this.link.route !== undefined;
  }

  private timers: ReturnType<typeof setTimeout>[] = [];

  /** Still no hello from the other device after a while: say so, with a Retry. */
  private armStall() {
    this.timers.push(
      setTimeout(() => {
        if (this.connected || this.closed) return;
        this.note('stalled: the other device has not answered');
        patchPeer(this.id, { stalled: true });
      }, STALL_MS),
    );
  }

  private sayHi() {
    // Ties the hello to this pair's own key exchange, whichever route carries it. (The WebRTC
    // certificates are authenticated separately: their fingerprints travel sealed with that same key.)
    this.hash = sessionHash(this.pakeKey!, 'bloop-session', 'bloop-session');
    const { key, secret } = this.mesh.id;
    this.send({ t: 'hi', key, ...this.mesh.me, sig: b64(sign(this.hash, secret)) });
  }

  /** The device proves it holds its key, over this exact connection. */
  async verifyHi(m: Extract<Ctrl, { t: 'hi' }>) {
    if (!this.hash || !this.base || !verify(unb64(m.sig), this.hash, m.key)) {
      patch({ error: 'tampered' });
      return this.mesh.gone(this, false);
    }
    // From here on every message is sealed with a key from the PAKE key plus both identity keys.
    const appKey = await deriveAppKey(this.base, this.mesh.id.key, m.key);
    this.tx = new Sealer(appKey, this.dir, Stream.ctrl);
    this.rx = new Opener(appKey, this.other, Stream.ctrl);
    this.device = {
      key: m.key,
      name: cleanName(m.name) ?? 'Device',
      kind: m.kind,
      owner: cleanName(m.owner),
    };
    this.connected = true;
    if (this.mesh.holds(this)) return this.mesh.hold(this);
    this.finishHi();
  }

  /** Shows this device as connected and starts talking to it. */
  finishHi() {
    perf.connected();
    const safety = safetyHash(this.mesh.id.key, this.device!.key);
    patchPeer(this.id, {
      state: 'connected',
      stalled: false,
      device: this.device,
      code: safetyFruits(safety),
      number: safetyNumber(safety),
    });
    this.mesh.ready(this);
  }

  /** Opens one control message from the wire. Anything that doesn't authenticate is dropped. */
  private async onCtrlWire(wire: string) {
    let m: Ctrl;
    try {
      const f = unb64(wire);
      const hi = f[0] === Stream.hi;
      if (!hi && f[0] !== Stream.ctrl) return;
      const opener = hi ? this.hiRx : this.rx;
      if (!opener || (hi && this.device)) return;
      m = JSON.parse(new TextDecoder().decode(await opener.open(f.subarray(1))));
      if ((m.t === 'hi') !== hi) return;
    } catch (e) {
      // Said again after a route change, and we already have it.
      if (String(e).includes('replayed')) return;
      console.warn('bloop: dropped a control message that failed its check', String(e));
      return;
    }
    await this.mesh.onCtrl(this, m);
  }

  /** Opens one data frame: [4-byte transfer tag][counter][ciphertext]. Frames of an older transfer are skipped. */
  private onDataWire(raw: ArrayBuffer) {
    this.writes = this.writes
      .then(async () => {
        const x = this.xferRx;
        const buf = new Uint8Array(raw);
        if (!x || !this.incoming || buf.length < 4 || x.tag.some((b, i) => b !== buf[i])) return;
        let plain: Uint8Array;
        try {
          plain = await x.o.open(buf.subarray(4));
        } catch {
          return this.mesh.chunkBad(this);
        }
        await this.mesh.onChunk(this, plain);
      })
      .catch((err) => console.warn('bloop write', err));
  }

  /** Resolves once every chunk received so far is stored. */
  flushWrites() {
    return this.writes;
  }

  /** The biggest piece of a file the route in use carries in one message. */
  chunkSize() {
    const direct = chunkSize(this.webrtc?.pc.sctp?.maxMessageSize);
    return (this.link.route === 'relay' ? RELAY_CHUNK : direct) - DATA_OVERHEAD;
  }

  /** Sender: a fresh key for this attempt. Returns the offer with the key's salt added. */
  async startSend(offer: FileOffer): Promise<FileOffer> {
    const salt = crypto.getRandomValues(new Uint8Array(16));
    const key = await deriveTransferKey(this.base!, this.mesh.id.key, this.device!.key, salt);
    this.xferTx = { tag: salt.slice(0, 4), s: new Sealer(key, this.dir, Stream.data) };
    return { ...offer, ks: b64(salt) };
  }

  /** Sender: seals one chunk and puts it on the data channel. */
  async sendChunk(chunk: Uint8Array) {
    const x = this.xferTx!;
    const frame = await x.s.seal(chunk);
    const out = new Uint8Array(4 + frame.length);
    out.set(x.tag);
    out.set(frame, 4);
    this.link.sendData(out);
  }

  /** Receiver: the key for the incoming file, from the salt in its offer. */
  async startReceive(offer: FileOffer) {
    const salt = offer.ks ? unb64(offer.ks) : undefined;
    if (!salt || salt.length !== 16) throw new Error('the offer carries no transfer key');
    const key = await deriveTransferKey(this.base!, this.mesh.id.key, this.device!.key, salt);
    this.xferRx = { tag: salt.slice(0, 4), o: new Opener(key, this.other, Stream.data) };
  }

  private async updateVia() {
    const stats = await this.webrtc!.pc.getStats();
    let pairId: string | undefined;
    stats.forEach((s) => {
      if (s.type === 'transport' && s.selectedCandidatePairId) pairId = s.selectedCandidatePairId;
    });
    stats.forEach((s) => {
      if (!pairId && s.type === 'candidate-pair' && s.nominated && s.state === 'succeeded')
        pairId = s.id;
    });
    const pair = pairId ? stats.get(pairId) : undefined;
    const typeOf = (id?: string) => (id ? stats.get(id)?.candidateType : undefined);
    if (pair)
      this.pair = `${typeOf(pair.localCandidateId)} to ${typeOf(pair.remoteCandidateId)}`;
    this.note(`selected pair ${this.pair ?? 'unknown'}`);
    const via = pair ? routeOf(typeOf(pair.localCandidateId), typeOf(pair.remoteCandidateId)) : undefined;
    if (via === 'relay' && useBloop.getState().directOnly) {
      // "Direct only" means never a relay: drop this connection and say why.
      patch({ warning: DIRECT_ONLY_BLOCKED });
      this.mesh.gone(this, false);
      return;
    }
    if (this.direct) patchPeer(this.id, { via });
  }

  /** Seals and sends a control message, strictly in order. Only our `hi` goes under the room key. */
  send(m: Ctrl) {
    this.ctrlTail = this.ctrlTail
      .then(async () => {
        const stream: StreamId = m.t === 'hi' ? Stream.hi : Stream.ctrl;
        const sealer = m.t === 'hi' ? this.hiTx : this.tx;
        if (this.closed || !sealer) return;
        const frame = await sealer.seal(textEnc.encode(JSON.stringify(m)));
        const out = new Uint8Array(1 + frame.length);
        out[0] = stream;
        out.set(frame, 1);
        this.link.sendCtrl(b64(out));
      })
      .catch((e) => console.warn('bloop send', String(e)));
  }

  /** Answers that arrived before anyone waited for them (a receiver can give up mid-transfer). */
  private early = new Map<string, Ctrl>();
  /** Files the receiver has paused (sender side). */
  paused = new Set<string>();
  /** Files this device cancelled while sending (sender side). */
  aborted = new Set<string>();

  hasEarly(id: string, kind: 'accept' | 'result') {
    return this.early.has(`${id}:${kind}`);
  }

  /** A fresh offer starts from a clean slate. */
  offer(o: FileOffer) {
    this.early.delete(`${o.id}:accept`);
    this.early.delete(`${o.id}:result`);
    this.send(o);
  }

  wait(id: string, kind: 'accept' | 'result'): Promise<Ctrl> {
    return new Promise((resolve, reject) => {
      if (this.closed) return reject(new Error('closed'));
      const slot = `${id}:${kind}`;
      const seen = this.early.get(slot);
      if (seen) {
        this.early.delete(slot);
        return resolve(seen);
      }
      // A new route means the offer may have been lost with the old one: stop waiting and offer again.
      const moved = () => {
        this.rerouted.delete(moved);
        this.waiters.delete(slot);
        reject(new Error(REROUTED));
      };
      this.rerouted.add(moved);
      this.waiters.set(slot, {
        resolve: (m) => {
          this.rerouted.delete(moved);
          resolve(m);
        },
        reject,
      });
    });
  }

  /** Called when the route changes, so nothing keeps waiting on the old one. */
  private rerouted = new Set<() => void>();

  resolve(id: string, kind: 'accept' | 'result', m: Ctrl) {
    const slot = `${id}:${kind}`;
    // A result that arrives while we still wait for "accept" means the receiver refused the file.
    const key =
      !this.waiters.has(slot) && kind === 'result' && this.waiters.has(`${id}:accept`)
        ? `${id}:accept`
        : slot;
    const w = this.waiters.get(key);
    if (!w) {
      this.early.set(slot, m);
      return;
    }
    this.waiters.delete(key);
    w.resolve(m);
  }

  /** After a failed file: let bytes already in flight arrive, so they can't leak into the next file. */
  async settle() {
    for (let i = 0; i < 100 && !this.closed && (this.link.data?.bufferedAmount ?? 0) > 0; i++)
      await new Promise((r) => setTimeout(r, 50));
    await new Promise((r) => setTimeout(r, 300));
  }

  drained(): Promise<void> {
    return new Promise((resolve, reject) => {
      const ch = this.link.data;
      if (!ch) return resolve();
      // The relay shares one socket with everyone else, which fills and empties without a word.
      const look = setInterval(() => ch.bufferedAmount <= LOW_WATER && done(), 50);
      const done = () => {
        clearInterval(look);
        ch.removeEventListener('bufferedamountlow', done);
        ch.removeEventListener('close', done);
        this.rerouted.delete(done);
        this.onClose.delete(done);
        if (this.closed) reject(new Error('closed'));
        else resolve();
      };
      ch.addEventListener('bufferedamountlow', done);
      ch.addEventListener('close', done);
      this.rerouted.add(done);
      this.onClose.add(done);
    });
  }

  cutDirect() {
    this.webrtc?.close();
    this.link.setDirect(undefined);
  }

  /** We are hanging up on this device: nothing more is sent to it or shown for it. */
  leaving = false;
  mute() {
    this.leaving = true;
    this.connected = false;
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    this.connected = false;
    for (const w of this.waiters.values()) w.reject(new Error('closed'));
    this.waiters.clear();
    // Chunks still queued here must not be written under a newer connection's feet.
    this.incoming = undefined;
    for (const f of [...this.onClose]) f();
    this.timers.forEach(clearTimeout);
    this.relayCh.forEach((c) => c.close());
    this.webrtc?.close();
  }
}
