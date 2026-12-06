import PartySocket from 'partysocket';
import { celebrate } from './lib/confetti.ts';
import { notify } from './lib/desktop.ts';
import { MAX_FAILS, type ClientMsg, type RoomCode, type ServerMsg } from '@bloop/shared';
import { SIGNAL_HOST, SIGNAL_HTTP, type Kind } from './lib/env.ts';
import {
  b64,
  fingerprint,
  open,
  openRaw,
  safetyEmojis,
  seal,
  sealRaw,
  sessionHash,
  signalKey,
  unb64,
  type Box,
} from './lib/crypto.ts';
import { sign, verify, type Identity } from './lib/identity.ts';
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
import { storage } from './lib/storage.ts';
import { Incoming, chunkSize, chunks, type FileOffer } from './lib/transfer.ts';
import type { Device } from './lib/people.ts';
import { patch, patchPeer, removePeer, updateInbox, useBloop, type RoomError } from './store.ts';

/** The only peer an offline pairing ever has. */
const OFFLINE_PEER = 'offline';
const textEnc = new TextEncoder();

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
  | { t: 'hi'; key: string; name: string; kind: Kind; sig: string }
  | { t: 'text'; id: string; body: string }
  | { t: 'chat'; id: string; body: string; at: number }
  | { t: 'typing' }
  | FileOffer
  | { t: 'accept'; id: string; offset: number }
  | { t: 'prog'; id: string; bytes: number }
  | { t: 'ok' | 'bad'; id: string };

interface Job {
  offer: FileOffer;
  file: Blob;
}

const HIGH_WATER = 4 * 1024 * 1024;
const PROGRESS_STEP = 1024 * 1024;
const FALLBACK_ICE: RTCIceServer[] = [{ urls: 'stun:stun.l.google.com:19302' }];

export class Mesh {
  readonly myId = crypto.randomUUID();
  readonly iceServers: Promise<RTCIceServer[]>;
  private resolveIce!: (s: RTCIceServer[]) => void;
  private iceRequested = false;
  private socket?: PartySocket;
  private peers = new Map<string, Peer>();
  private present = new Set<string>();
  /** Peers that arrived after us: if they fail the code check, we report them. */
  private newcomers = new Set<string>();
  private fails = 0;
  private outbox = new Map<string, Job[]>();
  private busy = new Set<string>();
  private lastTyping = 0;
  private mode: 'create' | 'join' | 'rejoin';

  constructor(
    readonly code: RoomCode,
    create: boolean,
    readonly id: Identity,
    readonly me: { name: string; kind: Kind },
    /** Pair over QR codes with no server: the host shows the first code, the guest makes the offer. */
    readonly offline?: 'host' | 'guest',
  ) {
    this.mode = create ? 'create' : 'join';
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
      me: { key: id.key, ...me },
      peers: {},
      inbox: [],
      chat: [],
      sending: {},
      joined: [],
    });
    // Some engines (e.g. Playwright's WebKit on Windows) ship without WebRTC: say so instead of hanging.
    if (typeof RTCPeerConnection === 'undefined') {
      this.fail('unsupported');
    } else if (offline) {
      patch({ status: 'open' });
      this.connect(OFFLINE_PEER);
    } else {
      this.socket = new PartySocket({
        host: SIGNAL_HOST,
        protocol: location.protocol === 'https:' ? 'wss' : 'ws',
        party: 'room',
        room: code.nameplate,
        id: this.myId,
        query: () => ({ mode: this.mode }),
      });
      this.socket.addEventListener('message', (e) => this.onSignal(JSON.parse(e.data)));
      this.socket.addEventListener('close', () => {
        if (useBloop.getState().status === 'open') patch({ status: 'connecting' });
      });
    }
  }

  signal(m: ClientMsg) {
    this.socket?.send(JSON.stringify(m));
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
        for (const id of m.ids) this.connect(id);
        break;
      case 'join':
        this.newcomers.add(m.id);
        if (this.fails >= MAX_FAILS) return; // someone kept guessing codes: stop letting new devices in
        if (!this.peers.get(m.id)?.connected) this.connect(m.id);
        break;
      case 'leave': {
        this.present.delete(m.id);
        // A device whose signaling dropped can still be connected directly; keep it until WebRTC says otherwise.
        const p = this.peers.get(m.id);
        if (p && !p.connected) this.gone(p);
        break;
      }
      case 'relay': {
        const d = m.data as Relay;
        let p = this.peers.get(m.from);
        // A fresh PAKE message on a finished peer means the other side restarted the connection.
        if (!p || (d.k === 'pake' && p.pakeDone)) p = this.connect(m.from);
        p.handle(d);
        break;
      }
      case 'error':
        this.fail(m.code === 'kicked' ? 'wrong-code' : m.code);
    }
  }

  private connect(id: string): Peer {
    this.present.add(id);
    this.peers.get(id)?.close();
    const p = new Peer(this, id);
    this.peers.set(id, p);
    patchPeer(id, {
      state: 'verifying',
      since: Date.now(),
      device: undefined,
      via: undefined,
      emojis: undefined,
    });
    return p;
  }

  private fail(error: RoomError) {
    patch({ status: 'error', error });
    this.leave();
  }

  leave() {
    this.socket?.close();
    for (const p of this.peers.values()) p.close();
    this.peers.clear();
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

  gone(p: Peer, retry = true) {
    if (p.closed) return;
    p.close();
    if (this.peers.get(p.id) === p) this.peers.delete(p.id);
    removePeer(p.id);
    if (p.device) {
      this.busy.delete(p.device.key);
      const key = p.device.key;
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

  /** Test hook: drop direct connections (one, or all) as if the network failed. */
  drop(id?: string) {
    for (const p of [...this.peers.values()]) if (!id || p.id === id) this.gone(p);
  }

  ready(p: Peer) {
    const key = p.device!.key;
    patch((s) => ({
      joined: [...s.joined.filter((k) => k !== key), key],
      known: { ...s.known, [key]: p.device! },
    }));
    this.pump(key);
  }

  private connected(): Peer[] {
    return [...this.peers.values()].filter((p) => p.connected);
  }

  private peerFor(key: string) {
    return this.connected().find((p) => p.device!.key === key);
  }

  targets(): string[] {
    const { excluded } = useBloop.getState();
    return [...new Set(this.connected().map((p) => p.device!.key))].filter(
      (k) => !excluded.includes(k),
    );
  }

  sendText(body: string, keys = this.targets()) {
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
    for (const file of files) {
      const offer: FileOffer = {
        t: 'file',
        id: crypto.randomUUID(),
        name: file.name,
        size: file.size,
        mime: file.type,
        hash: await storage.hashFile(file),
      };
      for (const k of keys) this.outbox.set(k, [...(this.outbox.get(k) ?? []), { offer, file }]);
    }
    keys.forEach((k) => this.pump(k));
  }

  /** Sends queued files to one device, one at a time. A job stays queued until confirmed, so a reconnect resumes it. */
  private async pump(key: string) {
    const job = this.outbox.get(key)?.[0];
    const p = this.peerFor(key);
    if (!job || !p || this.busy.has(key)) return;
    this.busy.add(key);
    try {
      p.send(job.offer);
      const { offset } = (await p.wait(job.offer.id, 'accept')) as { offset: number };
      const size = chunkSize(p.pc!.sctp?.maxMessageSize);
      for await (const c of chunks(job.file, offset, size)) {
        if (p.closed) throw new Error('peer gone');
        if (p.data!.bufferedAmount > HIGH_WATER) await p.drained();
        p.data!.send(c as Uint8Array<ArrayBuffer>);
      }
      const result = await p.wait(job.offer.id, 'result');
      this.outbox.get(key)!.shift();
      patch((s) => ({ sending: { ...s.sending, [key]: 1 } }));
      if (result.t === 'ok') celebrate();
      setTimeout(
        () =>
          patch((s) => {
            const { [key]: _, ...sending } = s.sending;
            return { sending };
          }),
        1200,
      );
    } catch {
      return; // connection dropped: the job stays queued and resumes when the device reconnects
    } finally {
      this.busy.delete(key);
    }
    this.pump(key);
  }

  async onCtrl(p: Peer, m: Ctrl) {
    if (m.t === 'hi') return p.verifyHi(m);
    if (!p.device) return;
    const from = p.device.key;
    switch (m.t) {
      case 'text':
        patch((s) => ({ inbox: [{ id: m.id, from, at: Date.now(), text: m.body }, ...s.inbox] }));
        break;
      case 'chat':
        patch((s) => {
          const { [from]: _, ...typing } = s.typing;
          return { chat: [...s.chat, { id: m.id, from, body: m.body, at: m.at }], typing };
        });
        break;
      case 'typing':
        patch((s) => ({ typing: { ...s.typing, [from]: Date.now() } }));
        break;
      case 'file': {
        const store = `${from.slice(0, 16)}-${m.hash.slice(0, 32)}`;
        p.incoming = new Incoming(m, storage, store);
        p.lastProgress = await p.incoming.start();
        if (p.lastProgress) console.info(`bloop: resuming ${m.name} at ${p.lastProgress}`);
        const file = {
          name: m.name,
          size: m.size,
          mime: m.mime,
          store,
          received: p.lastProgress,
          status: 'receiving' as const,
        };
        patch((s) =>
          s.inbox.some((i) => i.id === m.id)
            ? { inbox: s.inbox.map((i) => (i.id === m.id ? { ...i, file } : i)) }
            : { inbox: [{ id: m.id, from, at: Date.now(), file }, ...s.inbox] },
        );
        p.send({ t: 'accept', id: m.id, offset: p.lastProgress });
        if (m.size === 0) await this.onChunk(p, new Uint8Array());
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

  async onChunk(p: Peer, chunk: Uint8Array) {
    const inc = p.incoming;
    if (!inc) return;
    const r = await inc.push(chunk);
    const id = inc.offer.id;
    if (r === 'more') {
      if (inc.received - p.lastProgress >= PROGRESS_STEP) {
        p.lastProgress = inc.received;
        p.send({ t: 'prog', id, bytes: inc.received });
        updateInbox(id, (i) => ({ ...i, file: { ...i.file!, received: inc.received } }));
      }
      return;
    }
    p.incoming = undefined;
    p.send({ t: r === 'done' ? 'ok' : 'bad', id });
    updateInbox(id, (i) => ({
      ...i,
      file: { ...i.file!, received: inc.offer.size, status: r === 'done' ? 'done' : 'bad' },
    }));
    if (r === 'done') {
      celebrate();
      void notify('Bloop', `Received ${inc.offer.name}`);
    }
  }
}

class Peer {
  readonly initiator: boolean;
  pakeDone = false;
  connected = false;
  closed = false;
  device?: Device;
  pc?: RTCPeerConnection;
  data?: RTCDataChannel;
  incoming?: Incoming;
  lastProgress = 0;
  private ctrl?: RTCDataChannel;
  private pake?: Awaited<ReturnType<typeof startPake>>;
  private pakeKey?: Uint8Array;
  private key?: CryptoKey;
  private hash?: Uint8Array;
  private iceQueue: RTCIceCandidateInit[] = [];
  private chain: Promise<unknown> = Promise.resolve();
  private writes: Promise<unknown> = Promise.resolve();
  private onClose: (() => void)[] = [];
  private waiters = new Map<string, { resolve: (m: Ctrl) => void; reject: (e: Error) => void }>();

  constructor(
    private mesh: Mesh,
    readonly id: string,
  ) {
    // Offline, the guest makes the offer so the whole pairing takes three codes, not four.
    this.initiator = mesh.offline ? mesh.offline === 'guest' : mesh.myId < id;
    this.run(async () => {
      const pair = mesh.offline ? 'offline' : [mesh.myId, id].sort().join(':');
      this.pake = await startPake(mesh.code.password, `bloop/v1/${mesh.code.nameplate}/${pair}`);
      this.relay({ k: 'pake', m: b64(this.pake.message()) });
    });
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
      this.key = await signalKey(this.pakeKey);
      this.relay({ k: 'hello', box: await seal(this.key, 'bloop') });
      if (this.mesh.offline && this.initiator) {
        // No round trip to wait for: the offer travels in the same code as our PAKE message.
        const pc = await this.makePc();
        await pc.setLocalDescription();
        await this.sendSdp(pc);
      }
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
      if (this.initiator && !this.mesh.offline) {
        const pc = await this.makePc();
        await pc.setLocalDescription();
        await this.sendSdp(pc);
      }
      return;
    }
    const value = await (
      d.k === 'sdp' && d.z
        ? (openSdp(this.key, d.box) as Promise<RTCSessionDescriptionInit & RTCIceCandidateInit>)
        : open<RTCSessionDescriptionInit & RTCIceCandidateInit>(this.key, d.box)
    ).catch(() => null);
    if (!value) return;
    if (d.k === 'sdp') {
      const pc = this.pc ?? (await this.makePc());
      await pc.setRemoteDescription(value);
      if (value.type === 'offer') {
        await pc.setLocalDescription();
        await this.sendSdp(pc);
      }
      for (const c of this.iceQueue.splice(0)) await pc.addIceCandidate(c).catch(() => {});
    } else if (this.pc?.remoteDescription) {
      await this.pc.addIceCandidate(value).catch(() => {});
    } else {
      this.iceQueue.push(value);
    }
  }

  private async makePc() {
    const pc = (this.pc = new RTCPeerConnection({ iceServers: await this.mesh.iceServers }));
    // Pre-agreed channels: no renegotiation, and file bytes never queue behind chat.
    this.ctrl = pc.createDataChannel('ctrl', { negotiated: true, id: 0 });
    this.data = pc.createDataChannel('data', { negotiated: true, id: 1 });
    this.data.binaryType = 'arraybuffer';
    this.data.bufferedAmountLowThreshold = 1024 * 1024;
    pc.onicecandidate = async (e) => {
      if (e.candidate && this.key && !this.mesh.offline)
        this.relay({ k: 'ice', box: await seal(this.key, e.candidate.toJSON()) });
    };
    pc.onconnectionstatechange = () => {
      const s = pc.connectionState;
      if (s === 'connected') this.updateVia();
      if (s === 'failed' || s === 'closed') this.mesh.gone(this);
      if (s === 'disconnected')
        setTimeout(() => pc.connectionState !== 'connected' && this.mesh.gone(this), 8000);
    };
    this.ctrl.onopen = () => this.run(() => this.sayHi());
    this.ctrl.onmessage = (e) => this.run(() => this.mesh.onCtrl(this, JSON.parse(e.data)));
    this.ctrl.onclose = () => this.mesh.gone(this);
    this.data.onmessage = (e) => {
      this.writes = this.writes
        .then(() => this.mesh.onChunk(this, new Uint8Array(e.data)))
        .catch((err) => console.warn('bloop write', err));
    };
    return pc;
  }

  private sayHi() {
    const pc = this.pc!;
    this.hash = sessionHash(
      this.pakeKey!,
      fingerprint(pc.localDescription!.sdp),
      fingerprint(pc.remoteDescription!.sdp),
    );
    const { key, secret } = this.mesh.id;
    this.send({ t: 'hi', key, ...this.mesh.me, sig: b64(sign(this.hash, secret)) });
  }

  /** The device proves it holds its key, over this exact connection. */
  verifyHi(m: Extract<Ctrl, { t: 'hi' }>) {
    if (!this.hash || !verify(unb64(m.sig), this.hash, m.key)) {
      patch({ error: 'tampered' });
      return this.mesh.gone(this, false);
    }
    this.device = { key: m.key, name: String(m.name).slice(0, 40), kind: m.kind };
    this.connected = true;
    patchPeer(this.id, {
      state: 'connected',
      device: this.device,
      emojis: safetyEmojis(this.hash),
    });
    this.mesh.ready(this);
  }

  private async updateVia() {
    const stats = await this.pc!.getStats();
    let pairId: string | undefined;
    stats.forEach((s) => {
      if (s.type === 'transport' && s.selectedCandidatePairId) pairId = s.selectedCandidatePairId;
    });
    stats.forEach((s) => {
      if (!pairId && s.type === 'candidate-pair' && s.nominated && s.state === 'succeeded')
        pairId = s.id;
    });
    const pair = pairId ? stats.get(pairId) : undefined;
    const relayed = [pair?.localCandidateId, pair?.remoteCandidateId].some(
      (id) => id && stats.get(id)?.candidateType === 'relay',
    );
    patchPeer(this.id, { via: pair ? (relayed ? 'relay' : 'direct') : undefined });
  }

  send(m: Ctrl) {
    if (this.ctrl?.readyState === 'open') this.ctrl.send(JSON.stringify(m));
  }

  wait(id: string, kind: 'accept' | 'result'): Promise<Ctrl> {
    return new Promise((resolve, reject) => {
      if (this.closed) return reject(new Error('closed'));
      this.waiters.set(`${id}:${kind}`, { resolve, reject });
    });
  }

  resolve(id: string, kind: 'accept' | 'result', m: Ctrl) {
    this.waiters.get(`${id}:${kind}`)?.resolve(m);
    this.waiters.delete(`${id}:${kind}`);
  }

  drained(): Promise<void> {
    return new Promise((resolve, reject) => {
      const ch = this.data!;
      const done = () => {
        ch.removeEventListener('bufferedamountlow', done);
        ch.removeEventListener('close', done);
        if (this.closed) reject(new Error('closed'));
        else resolve();
      };
      ch.addEventListener('bufferedamountlow', done);
      ch.addEventListener('close', done);
      this.onClose.push(done);
    });
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    this.connected = false;
    for (const w of this.waiters.values()) w.reject(new Error('closed'));
    this.waiters.clear();
    this.onClose.splice(0).forEach((f) => f());
    this.pc?.close();
  }
}
