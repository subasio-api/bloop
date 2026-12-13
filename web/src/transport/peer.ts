import { b64, unb64 } from '../lib/crypto.ts';
import { sign, verify } from '../lib/identity.ts';
import { safetyFruits, safetyHash, safetyNumber } from '../lib/appCrypto.ts';
import type { Relay } from '../lib/offline.ts';
import { perf } from '../lib/perf.ts';
import { storage } from '../lib/storage.ts';
import type { FileOffer } from '../lib/transfer.ts';
import { cleanName, type Device } from '../lib/people.ts';
import { worthDeflating } from '../lib/deflate.ts';
import { canDeflate } from '../platform/compression.ts';
import { nativeTransfers } from '../platform/nativeTransfer.ts';
import { hasWebRtc } from '../platform/webrtc.ts';
import { patch, patchPeer } from '../store.ts';
import { cipher } from '../transfer/cipher.ts';
import { Inbound } from '../transfer/inbound.ts';
import type { Ctrl } from './ctrl.ts';
import { FileWaits } from './fileWaits.ts';
import { Handshake } from './handshake.ts';
import type { Link } from './link.ts';
import type { PeerHost } from './peerHost.ts';
import { PeerKeys } from './peerKeys.ts';
import { Routes } from './routes.ts';

/** A device that still hasn't answered after this long is shown with a Retry. */
const STALL_MS = 20_000;

/**
 * One other device in the room. It runs the handshake, proves both identities, and then carries
 * sealed control messages and file chunks over whichever route works (see `Routes`).
 */
export class Peer {
  readonly initiator: boolean;
  connected = false;
  closed = false;
  device?: Device;
  /** It said it is the desktop app, so files can go to it over iroh (`transfer/iroh.ts`). */
  iroh = false;
  /** It takes packed file chunks (`lib/deflate.ts`). */
  deflate = false;
  /** The routes to this device: the encrypted relay, and a direct link when there is one. */
  readonly link: Link;
  /** Control messages that arrived while we were still waiting to be let in. */
  deferred: Ctrl[] = [];
  readonly inbound = new Inbound();
  /** Sender side: the receiver's answers about each file. */
  readonly waits: FileWaits;
  /** Waiting for the host's OK (see Mesh.hold): nothing is shown, sent or accepted yet. */
  held = false;
  /** We are hanging up on this device: nothing more is sent to it or shown for it. */
  leaving = false;
  private readonly keys: PeerKeys;
  private readonly shake: Handshake;
  private readonly routes: Routes;
  private ctrlTail: Promise<unknown> = Promise.resolve();
  private chain: Promise<unknown> = Promise.resolve();
  private writes: Promise<unknown> = Promise.resolve();
  private timers: ReturnType<typeof setTimeout>[] = [];

  constructor(
    private mesh: PeerHost,
    readonly id: string,
  ) {
    // Offline, the guest makes the offer so the whole pairing takes three codes, not four.
    this.initiator = mesh.offline ? mesh.offline === 'guest' : mesh.myId < id;
    this.keys = new PeerKeys(this.initiator ? 0 : 1);
    this.routes = new Routes(mesh, id, this.keys, this.initiator, {
      closed: () => this.closed,
      connected: () => this.connected,
      onCtrl: (wire) => this.run(() => this.onCtrlWire(wire)),
      onData: (raw) => this.onDataWire(raw),
      sayHi: () => this.sayHi(),
      sendSdp: (pc) => this.shake.sendSdp(pc),
      sendCandidate: (c) => this.shake.sendCandidate(c),
      flushIce: (direct) => this.shake.flushIce(direct),
      gone: (retry) => this.mesh.gone(this, retry),
      note: (e) => this.note(e),
    });
    this.link = this.routes.link;
    this.waits = new FileWaits(this.routes.rerouted);
    this.shake = new Handshake(mesh, id, this.keys, this.initiator, {
      onHello: () => {
        patchPeer(this.id, { state: 'connecting' });
        return this.start();
      },
      wrongCode: () => this.mesh.wrongCode(this),
      current: () => this.routes.current,
      makeDirect: () => this.routes.makeDirect(),
      note: (e) => this.note(e),
    });
    if (!mesh.offline) this.armStall();
    this.run(() => this.shake.begin());
  }

  get pakeDone() {
    return this.shake.pakeDone;
  }

  /** A direct link that is working now. */
  get direct() {
    return this.routes.direct;
  }

  get up() {
    return !this.closed && this.link.route !== undefined;
  }

  note(event: string) {
    this.mesh.log.add(`peer ${this.id.slice(0, 8)}: ${event}`);
  }

  report() {
    const { pc, pair, relay } = this.routes.report();
    return {
      id: this.id.slice(0, 8),
      state: this.connected ? 'connected' : this.pakeDone ? 'connecting' : 'checking the code',
      initiator: this.initiator,
      held: this.held,
      pc,
      local: this.shake.localKinds,
      remote: this.shake.remoteKinds,
      pair,
      relay,
    };
  }

  /** Offline: messages waiting to be shown to the other device as a code. */
  async takeOut(): Promise<Relay[]> {
    await this.chain;
    return this.shake.takeOut();
  }

  /** Handles everything for this peer in order, one step at a time. */
  private run(f: () => unknown) {
    this.chain = this.chain
      .then(() => (this.closed ? undefined : f()))
      .catch((e) => console.warn('bloop peer', String(e)));
  }

  handle(d: Relay) {
    this.run(() => this.shake.onRelay(d));
  }

  /** An incoming relay frame (ciphertext), handled in order with everything else. */
  onFrame(frame: Uint8Array) {
    this.run(() => this.routes.receiveFrame(frame));
  }

  /** Both sides know the room code: talk through the relay now, and look for a direct path. */
  private start() {
    if (this.mesh.offline) return;
    this.routes.openRelay();
    this.sayHi();
    // Not awaited: fetching ICE servers must not hold up what arrives through the relay.
    if (hasWebRtc() && this.initiator)
      void this.routes
        .makeDirect()
        .then((d) => d.offer())
        .catch((e) => this.note(`no direct link: ${String(e)}`));
  }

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
    const hash = this.keys.helloHash();
    const { key, secret } = this.mesh.id;
    const iroh = nativeTransfers() ? { iroh: true } : {};
    const z = canDeflate() ? { z: true } : {};
    this.send({ t: 'hi', key, ...this.mesh.me, ...iroh, ...z, sig: b64(sign(hash, secret)) });
  }

  /** The device proves it holds its key, over this exact connection. */
  async verifyHi(m: Extract<Ctrl, { t: 'hi' }>) {
    if (!this.keys.canVerify || !verify(unb64(m.sig), this.keys.hash!, m.key)) {
      patch({ error: 'tampered' });
      return this.mesh.gone(this, false);
    }
    // From here on every message is sealed with a key from the PAKE key plus both identity keys.
    await this.keys.useApp(this.mesh.id.key, m.key);
    this.device = {
      key: m.key,
      name: cleanName(m.name) ?? 'Device',
      kind: m.kind,
      owner: cleanName(m.owner),
    };
    this.iroh = m.iroh === true;
    this.deflate = m.z === true && canDeflate();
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
    let m: Ctrl | undefined;
    try {
      m = await this.keys.open(wire, !!this.device);
    } catch (e) {
      // Said again after a route change, and we already have it.
      if (String(e).includes('replayed')) return;
      console.warn('bloop: dropped a control message that failed its check', String(e));
      return;
    }
    if (m) await this.mesh.onCtrl(this, m);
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
    return this.routes.chunkSize();
  }

  /** Resolves once the data channel has room again. */
  drained() {
    return this.routes.drained();
  }

  cutDirect() {
    this.routes.cutDirect();
  }

  /**
   * Sender: a fresh key for this attempt, and over the relay, packed chunks when they may shrink.
   * Returns the offer with the key's salt (and `z`) added.
   */
  async startSend(offer: FileOffer): Promise<FileOffer> {
    const salt = crypto.getRandomValues(new Uint8Array(16));
    const key = await this.keys.transferKey(this.mesh.id.key, this.device!.key, salt);
    const ks = b64(salt);
    const z = this.deflate && this.link.route === 'relay' && worthDeflating(offer.mime, offer.name);
    await cipher.start(ks, key, this.keys.dir, salt.slice(0, 4), z);
    const { z: _, ...rest } = offer;
    return z ? { ...rest, ks, z: 1 } : { ...rest, ks };
  }

  /** Receiver: the key for an incoming file, from the salt in its offer. Returns its chunks' tag. */
  async startReceive(offer: FileOffer, store: string) {
    const salt = offer.ks ? unb64(offer.ks) : undefined;
    if (!salt || salt.length !== 16) throw new Error('the offer carries no transfer key');
    const key = await this.keys.transferKey(this.mesh.id.key, this.device!.key, salt);
    await storage.openWith(store, key, this.keys.other, offer.size, offer.z === 1);
    return salt.slice(0, 4);
  }

  /** Seals and sends a control message, strictly in order. Only our `hi` goes under the room key. */
  send(m: Ctrl) {
    this.ctrlTail = this.ctrlTail
      .then(async () => {
        if (this.closed) return;
        const wire = await this.keys.seal(m);
        if (wire) this.link.sendCtrl(wire);
      })
      .catch((e) => console.warn('bloop send', String(e)));
  }

  /** Offers a file; a fresh offer starts from a clean slate. */
  offer(o: FileOffer) {
    this.waits.forget(o.id);
    this.send(o);
  }

  mute() {
    this.leaving = true;
    this.connected = false;
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    this.connected = false;
    this.waits.close();
    // Chunks still queued here must not be written under a newer connection's feet.
    this.inbound.clear();
    this.timers.forEach(clearTimeout);
    this.routes.close();
  }
}
