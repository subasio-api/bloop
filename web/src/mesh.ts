import PartySocket from 'partysocket';
import { celebrate } from './lib/confetti.ts';
import { bloop } from './lib/sound.ts';
import { mentions } from './lib/mention.ts';
import { perf } from './lib/perf.ts';
import { addUnread, isAway, noteLine, showSystem, systemNote, wants } from './lib/notify.ts';
import type { NoteEvent } from './lib/notify.ts';
import { MAX_FAILS, type ClientMsg, type RoomCode, type ServerMsg } from '@bloop/shared';
import { SIGNAL_HOST, SIGNAL_HTTP, SIGNAL_WS_PROTOCOL, type Kind } from './lib/env.ts';
import type { Identity } from './lib/identity.ts';
import { DATA_OVERHEAD } from './lib/appCrypto.ts';
import { decodeBundle, encodeBundle, type Relay } from './lib/offline.ts';
import { hashFile, sealedStorage, storage } from './lib/storage.ts';
import { cipher } from './transfer/cipher.ts';
import { ahead } from './transfer/sealed.ts';
import type { Arriving } from './transfer/inbound.ts';
import { SendQueue, type Queued } from './transfer/sendQueue.ts';
import { Incoming, chunks, displayName, type FileOffer } from './lib/transfer.ts';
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
import { GameCtl } from './lib/gameCtl.ts';
import { cleanName, effectiveExcluded, fullName, personName } from './lib/people.ts';
import { detailOf, type FailDetail, type Step } from './lib/debugInfo.ts';
import { definitelyTooBig } from './lib/storageFit.ts';
import type { Seat } from './transport/seat.ts';
import { REROUTED } from './transport/link.ts';
import { unwrap, wrap } from './lib/relayChannel.ts';
import { reasonFor, sayReason, type FailReason } from './lib/transferErrors.ts';
import { ConnectionLog, formatReport } from './transport/connectionLog.ts';
import type { Ctrl } from './transport/ctrl.ts';
import { Peer } from './transport/peer.ts';
import { HIGH_WATER } from './transport/routes.ts';
import type { PeerHost } from './transport/peerHost.ts';

/** The only peer an offline pairing ever has. */
const OFFLINE_PEER = 'offline';

interface Job {
  offer: FileOffer;
  file: Blob;
}

const PROGRESS_STEP = 1024 * 1024;
/** Progress is reported at most this often: every report redraws both screens. */
const PROGRESS_MS = 150;
const FALLBACK_ICE: RTCIceServer[] = [{ urls: 'stun:stun.cloudflare.com:3478' }];

export class Mesh implements PeerHost {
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
  private outbox = new SendQueue<Job>();
  /** Every file offered this session, by offer id, so a receiver's Retry can ask for it again. */
  private sent = new Map<string, Job>();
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
    if (import.meta.env.DEV && localStorage.getItem('bloop-test-autoallow') === '1')
      this.allow(p.id);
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
      const key = p.device.key;
      if (!this.peerFor(key)) this.games.peerGone(key);
      this.setSending(key, undefined);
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
    return this.preparing > 0 || this.outbox.keys().some((key) => this.peerFor(key) !== undefined);
  }

  private enqueue(key: string, job: Job) {
    this.outbox.add(key, job);
    this.pump(key);
  }

  /** Starts as many queued files to one device as may go at once. */
  private pump(key: string) {
    const p = this.peerFor(key);
    if (!p) return;
    for (let e; (e = this.outbox.take(key, p));) void this.sendOne(key, p, e);
  }

  /** Progress shown on a device's card; nothing to show takes it away. */
  private setSending(key: string, fraction: number | undefined) {
    patch((s) => {
      const { [key]: _, ...rest } = s.sending;
      return { sending: fraction === undefined ? rest : { ...rest, [key]: fraction } };
    });
  }

  /** One attempt at one file. It stays queued until confirmed, so a reconnect resumes it. */
  private async sendOne(key: string, p: Peer, entry: Queued<Job>) {
    const { job } = entry;
    const startedAt = performance.now();
    // If the route changes under this attempt it starts again, from the last chunk the receiver stored.
    const epoch = p.link.epoch;
    const moved = () => p.link.epoch !== epoch;
    let ks: string | undefined;
    try {
      // Every attempt gets a fresh transfer key, so a resume never reuses a nonce.
      const attempt = await p.startSend(job.offer);
      ks = attempt.ks;
      p.offer(attempt);
      let accepted = await p.waits.wait(job.offer.id, 'accept');
      // An answer to an earlier attempt, still on its way when the route changed: not ours.
      while (accepted.t === 'accept' && accepted.ks !== attempt.ks)
        accepted = await p.waits.wait(job.offer.id, 'accept');
      let result = accepted;
      if (accepted.t === 'accept') {
        const pieces = chunks(job.file, accepted.offset, p.chunkSize());
        for await (const frame of ahead(pieces, (c) => cipher.seal(attempt.ks!, c))) {
          if (p.closed) throw new Error('peer gone');
          if (p.waits.aborted.has(job.offer.id)) break; // the sender cancelled this file
          if (p.waits.hasEarly(job.offer.id, 'result')) break; // the receiver already gave up on this file
          while (
            p.waits.paused.has(job.offer.id) &&
            !p.closed &&
            !moved() &&
            !p.waits.hasEarly(job.offer.id, 'result')
          )
            await new Promise((r) => setTimeout(r, 100));
          if (p.waits.aborted.has(job.offer.id) || p.waits.hasEarly(job.offer.id, 'result')) break;
          if ((p.link.data?.bufferedAmount ?? 0) > HIGH_WATER) await p.drained();
          if (moved()) throw new Error(REROUTED);
          p.link.sendData(frame);
        }
        if (!p.waits.aborted.has(job.offer.id)) result = await p.waits.wait(job.offer.id, 'result');
      }
      this.outbox.finish(key, entry);
      if (p.waits.aborted.delete(job.offer.id)) {
        // The sender cancelled: not an error, so nothing is shown.
        this.setSending(key, this.outbox.fraction(key));
      } else if (result.t === 'bad' && result.reason === 'cancelled') {
        // The receiver chose not to take this file: that's not an error, so nothing is shown.
        this.setSending(key, this.outbox.fraction(key));
      } else if (result.t === 'bad') {
        this.sendFailed(key, job, result.reason ?? 'other', {
          step: 'write',
          errorName: 'ReceiverReported',
          errorMessage: `the other device reported: ${result.reason ?? 'other'}`,
          size: job.offer.size,
          type: job.offer.mime || undefined,
        });
      } else {
        if (result.t === 'ok') {
          perf.transfer(job.offer.size, performance.now() - startedAt);
          bloop('finished');
          celebrate();
        }
        // The last one shows a full bar for a moment.
        const last = !this.outbox.head(key);
        this.setSending(key, last ? 1 : this.outbox.fraction(key));
        if (last) setTimeout(() => this.outbox.head(key) || this.setSending(key, undefined), 1200);
      }
    } catch (e) {
      // Connection dropped or route changed: the file stays queued, and starts again from the last
      // chunk the receiver stored.
      const why = (e as Error)?.message ?? '';
      if (p.closed || why === 'closed' || why === 'peer gone' || why === REROUTED) return;
      // Anything else is a real failure (the file can't be read): say so instead of retrying forever.
      this.outbox.finish(key, entry);
      this.sendFailed(
        key,
        job,
        reasonFor(e) === 'other' ? 'read' : reasonFor(e),
        detailOf(e, 'read', job.file),
      );
    } finally {
      if (ks) void cipher.end(ks);
      this.outbox.release(entry, p);
      this.pump(key);
    }
  }

  private sendFailed(key: string, job: Job, reason: FailReason, detail?: FailDetail) {
    const id = `${job.offer.id}:${key}`;
    this.setSending(key, this.outbox.fraction(key));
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
    p.inbound.drop(m.id);
    await p.flushWrites();
    const before = useBloop.getState().inbox.find((i) => i.id === m.id)?.file;
    if (before?.status === 'done') return p.send({ t: 'ok', id: m.id });
    const incoming = new Incoming(m, sealedStorage, store, DATA_OVERHEAD);
    let arriving: Arriving;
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
      // Other files still arriving will take their share too.
      if (q && definitelyTooBig(m.size, q.quota, q.usage + p.inbound.stillToCome())) {
        const err = new Error(
          `No space available: file is ${m.size} bytes, browser storage has ${q.quota - q.usage} left`,
        );
        err.name = 'QuotaExceededError';
        throw err;
      }
      const tag = await p.startReceive(m, store);
      await incoming.start();
      arriving = p.inbound.add(tag, incoming);
    } catch (e) {
      show();
      this.receiveFailed(p, m, store, reasonFor(e), e, 'worker');
      return;
    }
    const have = incoming.received;
    if (have) console.info(`bloop: resuming ${m.name} at ${have}`);
    file.received = have;
    show();
    p.send({ t: 'accept', id: m.id, offset: have, ks: m.ks });
    if (m.size === 0) await this.onChunk(p, arriving, new Uint8Array());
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

  /** The sender's own Cancel on the file whose progress is shown: stop, and tell the receiver to drop it. */
  cancelSend(key: string) {
    const job = this.outbox.head(key);
    const p = this.peerFor(key);
    if (!job || !p) return;
    p.waits.aborted.add(job.offer.id);
    p.send({ t: 'abort', id: job.offer.id });
    // The receiver doesn't answer for a file it was told to drop, so stop waiting for one.
    p.waits.resolve(job.offer.id, 'result', { t: 'bad', id: job.offer.id, reason: 'cancelled' });
  }

  /** The receiver's own Cancel on a file that is still arriving: stop, delete the partial file, tell the sender. */
  cancelReceive(id: string) {
    const item = useBloop.getState().inbox.find((i) => i.id === id);
    const f = item?.file;
    if (!item || !f || f.status !== 'receiving') return;
    const p = this.peerFor(item.from);
    p?.inbound.drop(id);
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
    p.inbound.drop(offer.id);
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
          inbox: [
            { id: m.id, from, at: Date.now(), ask: { note: m.note.slice(0, 200) } },
            ...s.inbox,
          ],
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
        p.inbound.drop(m.id);
        void storage.remove(item.file.store).catch(() => {});
        clearTransferError(m.id, 'receive');
        patch((s) => ({ inbox: s.inbox.filter((i) => i.id !== m.id) }));
        break;
      }
      case 'pause':
        if (m.on) p.waits.paused.add(m.id);
        else p.waits.paused.delete(m.id);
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
        this.outbox.progress(from, m.id, m.bytes);
        this.setSending(from, this.outbox.fraction(from));
        break;
      case 'accept':
        p.waits.resolve(m.id, 'accept', m);
        break;
      case 'ok':
      case 'bad':
        p.waits.resolve(m.id, 'result', m);
        break;
    }
  }

  /** After re-checking the safety code of a device whose key changed: talk to it again. */
  trust(deviceKey: string, name: string) {
    trustNewKey(deviceKey, name);
    this.pump(deviceKey);
  }

  /** One encrypted chunk of an incoming file. The storage worker opens it as it writes it. */
  async onChunk(p: Peer, arriving: Arriving, chunk: Uint8Array) {
    const inc = arriving.incoming;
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
      const now = performance.now();
      const moved = inc.received - arriving.reported;
      if (moved >= PROGRESS_STEP && now - arriving.reportedAt >= PROGRESS_MS) {
        arriving.reportedAt = now;
        arriving.reported = inc.received;
        p.send({ t: 'prog', id, bytes: inc.received });
        updateInbox(id, (i) => ({ ...i, file: { ...i.file!, received: inc.received } }));
      }
      return;
    }
    p.inbound.drop(id);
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
