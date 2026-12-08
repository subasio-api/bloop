import type { ClientMsg, RoomCode } from '@bloop/shared';
import type { Kind } from '../lib/env.ts';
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
} from '../lib/crypto.ts';
import { sign, verify, type Identity } from '../lib/identity.ts';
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
} from '../lib/appCrypto.ts';
import {
  deflate,
  inflate,
  packSdp,
  unpackSdp,
  type PackedSdp,
  type Relay,
} from '../lib/offline.ts';
import { startPake } from '../lib/pake.ts';
import { perf } from '../lib/perf.ts';
import { storage } from '../lib/storage.ts';
import { chunkSize, type FileOffer } from '../lib/transfer.ts';
import { cleanName, type Device } from '../lib/people.ts';
import { routeOf } from '../lib/route.ts';
import { RELAY_CHUNK, RelayChannel } from '../lib/relayChannel.ts';
import { hasWebRtc } from '../platform/webrtc.ts';
import { patch, patchPeer, useBloop } from '../store.ts';
import { cipher } from '../transfer/cipher.ts';
import { Inbound, type Arriving } from '../transfer/inbound.ts';
import { candidateKind, type ConnectionLog } from './connectionLog.ts';
import type { Ctrl } from './ctrl.ts';
import { Direct } from './direct.ts';
import { Link, REROUTED, type RouteName } from './link.ts';
import { selectedPair } from './pair.ts';

/** A device that still hasn't answered after this long is shown with a Retry. */
export const STALL_MS = 20_000;
/** Sending waits once this much is queued on the data channel… */
export const HIGH_WATER = 4 * 1024 * 1024;
/** …until it has drained to this. */
const LOW_WATER = 1024 * 1024;
const textEnc = new TextEncoder();
const DIRECT_ONLY_BLOCKED =
  'A direct connection wasn’t possible, and “Direct only” is on, so bloop didn’t use a relay.';

/** What a peer needs from the room session it belongs to (implemented by `Mesh`). */
export interface PeerHost {
  readonly myId: string;
  readonly code: RoomCode;
  readonly id: Identity;
  /** Pairing over QR codes with no server. */
  readonly offline?: 'host' | 'guest';
  readonly log: ConnectionLog;
  readonly iceServers: Promise<RTCIceServer[]>;
  /** How this device introduces itself. */
  readonly me: { name: string; owner?: string; kind: Kind };
  /** Bytes still waiting to leave on the signaling socket. */
  readonly socketBacklog: number;
  signal(m: ClientMsg): void;
  /** One encrypted relay frame for a peer (ciphertext only). */
  signalFrame(to: string, frame: Uint8Array): void;
  /** Is this device still in the room, as far as the server knows? */
  here(id: string): boolean;
  /** Must this device wait for the host's OK before anything is shown or sent? */
  holds(p: Peer): boolean;
  hold(p: Peer): unknown;
  /** The device proved who it is and is let in. */
  ready(p: Peer): unknown;
  wrongCode(p: Peer): unknown;
  gone(p: Peer, retry?: boolean): unknown;
  onCtrl(p: Peer, m: Ctrl): Promise<unknown>;
  onChunk(p: Peer, arriving: Arriving, chunk: Uint8Array): Promise<unknown>;
}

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

export class Peer {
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
  readonly inbound = new Inbound();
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
    private mesh: PeerHost,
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
    const key = () => this.key!;
    const ctrl = new RelayChannel(0, put, key, backlog, cipher.sealRelay);
    const data = new RelayChannel(1, put, key, backlog, cipher.sealRelay);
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
      const f = await cipher.openRelay(this.key, frame).catch(() => null);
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

  /** One data frame: [4-byte transfer tag][counter][ciphertext]. Frames of an older attempt are skipped. */
  private onDataWire(raw: ArrayBuffer) {
    this.writes = this.writes
      .then(async () => {
        const buf = new Uint8Array(raw);
        const arriving = this.inbound.of(buf);
        if (arriving) await this.mesh.onChunk(this, arriving, buf);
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
    const ks = b64(salt);
    await cipher.start(ks, key, this.dir, salt.slice(0, 4));
    return { ...offer, ks };
  }

  /** Receiver: the key for an incoming file, from the salt in its offer. Returns its chunks' tag. */
  async startReceive(offer: FileOffer, store: string) {
    const salt = offer.ks ? unb64(offer.ks) : undefined;
    if (!salt || salt.length !== 16) throw new Error('the offer carries no transfer key');
    const key = await deriveTransferKey(this.base!, this.mesh.id.key, this.device!.key, salt);
    await storage.openWith(store, key, this.other);
    return salt.slice(0, 4);
  }

  private async updateVia() {
    const pair = await selectedPair(this.webrtc!.pc);
    if (pair) this.pair = `${pair.local} to ${pair.remote}`;
    this.note(`selected pair ${this.pair ?? 'unknown'}`);
    const via = pair ? routeOf(pair.local, pair.remote) : undefined;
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
    this.inbound.clear();
    for (const f of [...this.onClose]) f();
    this.timers.forEach(clearTimeout);
    this.relayCh.forEach((c) => c.close());
    this.webrtc?.close();
  }
}
