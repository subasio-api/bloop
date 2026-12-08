import PartySocket from 'partysocket';
import { bloop } from './lib/sound.ts';
import { mentions } from './lib/mention.ts';
import { perf } from './lib/perf.ts';
import { addUnread, isAway, noteLine, showSystem, systemNote, wants } from './lib/notify.ts';
import type { NoteEvent } from './lib/notify.ts';
import { type ClientMsg, type RoomCode, type ServerMsg } from '@bloop/shared';
import { SIGNAL_HOST, SIGNAL_HTTP, SIGNAL_WS_PROTOCOL, type Kind } from './lib/env.ts';
import type { Identity } from './lib/identity.ts';
import type { Relay } from './lib/offline.ts';
import type { Arriving } from './transfer/inbound.ts';
import type { Device } from './lib/people.ts';
import { patch, patchPeer, removePeer, trustNewKey, useBloop, type RoomError } from './store.ts';
import { linkDevices, LINK_PREFIX, parseLinkCode, senderName } from './lib/people.ts';
import { cleanDecor, type Decor } from './lib/decor.ts';
import { GameCtl } from './lib/gameCtl.ts';
import { cleanName, effectiveExcluded, fullName, personName } from './lib/people.ts';
import type { Seat } from './transport/seat.ts';
import { unwrap, wrap } from './lib/relayChannel.ts';
import { ConnectionLog, formatReport } from './transport/connectionLog.ts';
import type { Ctrl } from './transport/ctrl.ts';
import { Peer } from './transport/peer.ts';
import { Door } from './transport/door.ts';
import { Receiver } from './transfer/receiver.ts';
import { Sender } from './transfer/sender.ts';
import type { PeerHost } from './transport/peerHost.ts';

/** The only peer an offline pairing ever has. */
const OFFLINE_PEER = 'offline';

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
  /** Who gets in: Allow and Deny, waiting for the host, devices turned away. */
  private door = new Door({
    note: (line) => this.log.add(line),
    signal: (m) => this.signal(m),
    peer: (id) => this.peers.get(id),
    peers: () => [...this.peers.values()],
    gone: (p, retry) => this.gone(p, retry),
    hangUp: (p, why) => this.hangUp(p, why),
    onCtrl: (p, m) => this.onCtrl(p, m),
    alert: (e, device) => this.alertMe(e, device),
    fail: (error) => this.fail(error),
  });
  private sender = new Sender((key) => this.peerFor(key));
  private receiver = new Receiver({
    myKey: () => this.id.key,
    peerFor: (key) => this.peerFor(key),
    alert: (e, device, detail) => this.alertMe(e, device, detail),
  });
  private lastTyping = 0;
  private unwatch: () => void = () => {};
  private renameTimer?: ReturnType<typeof setTimeout>;
  private mode: 'create' | 'join' | 'rejoin';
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
          const host = this.door.hostToken ?? this.seat.hostToken;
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
      role: this.door.hostToken ? 'host' : 'guest',
      waiting: this.door.waiting,
      peers: [...this.peers.values()].map((p) => p.report(directOnly)),
      log: this.log.lines(),
    });
  }

  /** Offline: the next payload to show the other device (empty if nothing is waiting). */
  async offlineNext(): Promise<string> {
    const out = (await this.peers.get(OFFLINE_PEER)?.takeOut()) ?? [];
    if (!out.length) return '';
    const { encodeBundle } = await import('./lib/bundle.ts');
    return encodeBundle(out);
  }

  /** Offline: handles a payload scanned or pasted from the other device. Throws if it isn't one. */
  async offlineAccept(text: string): Promise<string> {
    const { decodeBundle } = await import('./lib/bundle.ts');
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
        this.door.stillWaiting(m.pending ?? []);
        // After a dropped signaling connection a direct link may still be working: leave those alone.
        for (const p of [...this.peers.values()])
          if (!m.ids.includes(p.id) && !p.direct) this.gone(p, false);
        for (const id of m.ids) {
          if (this.peers.get(id)?.direct) this.present.add(id);
          else this.connect(id);
        }
        break;
      case 'pending':
        this.door.waitForHost();
        break;
      case 'approved':
        this.door.letIn();
        for (const id of m.ids) if (!this.peers.has(id)) this.connect(id);
        break;
      case 'host':
        this.door.setHost(m.token);
        this.seat.keepHostToken(m.token);
        patch({ host: true });
        break;
      case 'lock':
        patch({ locked: m.on });
        break;
      case 'join':
        if (!this.door.arrived(m.id, m.pending)) return;
        if (this.door.shut) return; // someone kept guessing codes: stop letting new devices in
        if (!this.peers.get(m.id)?.connected) this.connect(m.id);
        break;
      case 'leave': {
        this.present.delete(m.id);
        this.door.left(m.id);
        // A device whose signaling dropped can still be connected directly; keep it until WebRTC says otherwise.
        const p = this.peers.get(m.id);
        // But a game with them can't go on: the room says they left, which beats waiting for WebRTC to time out.
        if (p?.device) this.games.peerGone(p.device.key);
        // Without a direct link there is no way to reach it any more.
        if (p && !p.direct) this.gone(p, false);
        break;
      }
      case 'relay': {
        if (this.door.isBlocked(m.from)) break;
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
    this.door.setLocked(on);
  }

  /** Is this connection on hold: we are waiting to be let in, or it is waiting for us (the host)? */
  holds(p: Peer): boolean {
    return this.door.holds(p);
  }

  /** Called once a held device has proved who it is: the host sees it as a request; a joiner just waits. */
  hold(p: Peer) {
    this.door.hold(p);
  }

  /** Host only: let a waiting device in. */
  allow(id: string) {
    this.door.allow(id);
  }

  /** Host only: turn a waiting device away. It is disconnected and never meets the others. */
  deny(id: string) {
    this.door.deny(id);
  }

  /** The person says this device's safety code doesn't match: disconnect it now and don't talk to it again. */
  reject(deviceKey: string) {
    this.door.reject(deviceKey);
  }

  wrongCode(p: Peer) {
    this.door.wrongCode(p);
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
      this.sender.clear(key);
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
    this.receiver.failNextWrite();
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
    this.door.announce(p);
    this.sender.pump(key);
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

  sendFiles(files: File[], keys = this.targets()) {
    return this.sender.sendFiles(files, keys);
  }

  /** A file is being prepared, or is on its way to a device that is here. */
  transferring(): boolean {
    return this.sender.transferring();
  }

  acceptOffer(id: string) {
    this.receiver.acceptOffer(id);
  }

  /** The receiver says no: the sender gets a quiet "cancelled" and no byte moves. */
  declineOffer(id: string) {
    this.receiver.declineOffer(id);
  }

  /** Pause or resume a file that is still arriving. The sender holds its chunks until resumed. */
  setPaused(id: string, on: boolean) {
    this.receiver.setPaused(id, on);
  }

  /** The sender's own Cancel on the file whose progress is shown: stop, and tell the receiver to drop it. */
  cancelSend(key: string) {
    this.sender.cancel(key);
  }

  /** The receiver's own Cancel on a file that is still arriving: stop, delete the partial file, tell the sender. */
  cancelReceive(id: string) {
    this.receiver.cancel(id);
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
    if (this.door.defer(p, m)) return;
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
      case 'file':
        await this.receiver.offer(p, m);
        break;
      case 'retry':
        if (!this.sender.resend(from, m.id)) p.send({ t: 'nojob', id: m.id });
        break;
      case 'abort':
        this.receiver.aborted(p, m.id);
        break;
      case 'pause':
        if (m.on) p.waits.paused.add(m.id);
        else p.waits.paused.delete(m.id);
        break;
      case 'nojob':
        this.receiver.noJob(from, m.id);
        break;
      case 'prog':
        this.sender.progress(from, m.id, m.bytes);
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
    this.sender.pump(deviceKey);
  }

  /** One encrypted chunk of an incoming file. */
  onChunk(p: Peer, arriving: Arriving, chunk: Uint8Array) {
    return this.receiver.onChunk(p, arriving, chunk);
  }
}
