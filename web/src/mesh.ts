import type { ClientMsg, RoomCode } from '@bloop/shared';
import { browserInfo, type Kind } from './platform/device.ts';
import { pageOrigin } from './platform/page.ts';
import { hasPeerConnection } from './platform/webrtc.ts';
import { GameCtl } from './lib/gameCtl.ts';
import type { Identity } from './lib/identity.ts';
import { cleanName, personName } from './lib/people.ts';
import { perf } from './lib/perf.ts';
import { freshRoom } from './room/fresh.ts';
import { checkKeyChange, keepVerifiedName } from './room/keys.ts';
import { Messages } from './room/messages.ts';
import { patch, trustNewKey, useBloop, type RoomError } from './store.ts';
import { onTransferMsg } from './transfer/control.ts';
import type { Arriving } from './transfer/inbound.ts';
import type { Outgoing } from './transfer/outgoing.ts';
import { outbox, loadOutbox } from './transfer/outboxStore.ts';
import { Flusher } from './transfer/outboxFlush.ts';
import { Receiver } from './transfer/receiver.ts';
import { Sender } from './transfer/sender.ts';
import { ConnectionLog, formatReport } from './transport/connectionLog.ts';
import type { Ctrl } from './transport/ctrl.ts';
import { Door } from './transport/door.ts';
import { FrameRoutes } from './transport/frameRoutes.ts';
import { OFFLINE_PEER, offlineAccept, offlineNext } from './transport/offlinePair.ts';
import type { Peer } from './transport/peer.ts';
import type { PeerHost } from './transport/peerHost.ts';
import { Roster } from './transport/roster.ts';
import type { Seat } from './transport/seat.ts';
import { onServerMsg, type ServerMsgHost } from './transport/serverMsgs.ts';
import { Signaling } from './transport/signaling.ts';

/**
 * One room session: the signaling connection, the devices in the room, and what goes between them.
 * The parts live in `transport/`, `transfer/` and `room/`; this ties them together for the peers and the UI.
 */
export class Mesh implements PeerHost {
  readonly myId: string;
  readonly log = new ConnectionLog();
  readonly iceServers: Promise<RTCIceServer[]>;
  private signaling?: Signaling;
  /** Where relay frames go: the Worker, or an iroh relay. */
  frames?: FrameRoutes;
  private peers: Roster = new Roster(this, (key) => {
    if (!this.peers.peerFor(key)) this.games.peerGone(key);
    this.sender.clear(key);
  });
  /** Who gets in: Allow and Deny, waiting for the host, devices turned away. */
  readonly door: Door = new Door({
    note: (line) => this.log.add(line),
    signal: (m) => this.signal(m),
    peer: (id) => this.peers.get(id),
    peers: () => this.peers.all(),
    gone: (p, retry) => this.peers.gone(p, retry),
    hangUp: (p, why) => this.peers.hangUp(p, why),
    onCtrl: (p, m) => this.onCtrl(p, m),
    fail: (error) => this.fail(error),
  });
  readonly sender: Sender = new Sender((key) => this.peers.peerFor(key));
  /** Files waiting for a person who wasn't here go once their device arrives. */
  private readonly waiting = new Flusher(
    outbox,
    (file, key, settled) => void this.sender.sendFiles([file], [key], settled),
    (key) => !!useBloop.getState().keyChanged[key],
  );
  readonly receiver: Receiver = new Receiver({
    myKey: () => this.id.key,
    peerFor: (key) => this.peers.peerFor(key),
  });
  readonly messages: Messages = new Messages({
    myKey: () => this.id.key,
    me: () => this.me,
    connected: () => this.peers.connected(),
  });
  /** Minigames. Their messages only ever go over the encrypted data channel. */
  readonly games: GameCtl = new GameCtl({
    me: () => this.id.key,
    send: (keys, g) => {
      for (const p of this.peers.connected())
        if (keys.includes(p.device!.key)) p.send({ t: 'game', g });
    },
    connected: () => this.peers.connected().map((p) => p.device!.key),
    name: (key) => {
      const s = useBloop.getState();
      const d = s.known[key];
      const group = s.groups.find((g) => g.members.includes(key));
      return group?.name ?? (d ? personName(d, s.renames) : 'Someone');
    },
  });
  private unwatch: () => void = () => {};
  private mode: 'create' | 'join' | 'rejoin';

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
    /** A 1-on-1: the one saved person (identity key) who may come in. */
    only?: string,
  ) {
    this.myId = seat.id;
    this.door.only = only;
    this.mode = create ? 'create' : 'join';
    this.unwatch = this.watchSettings();
    perf.joinStart();
    patch(freshRoom(code, { key: id.key, ...this.me }));
    if (offline) {
      // Offline there is no server and no internet: local candidates only.
      this.iceServers = Promise.resolve([]);
      // Without WebRTC the relay still works; offline pairing has nothing but WebRTC.
      if (!hasPeerConnection()) this.fail('unsupported');
      else {
        patch({ status: 'open' });
        this.peers.connect(OFFLINE_PEER);
      }
      return;
    }
    const onServer: ServerMsgHost = {
      peers: this.peers,
      door: this.door,
      games: this.games,
      seat,
      joined: () => (this.mode = 'rejoin'),
      fail: (error) => this.fail(error),
      newWords: (password, pausedUntil) => {
        // Links keep working (they carry the room's secret); the code to say out loud is new.
        this.code.password = password;
        patch({
          code: { ...this.code },
          warning: pausedUntil
            ? 'Someone kept guessing this room’s code, so joining by the spoken code is paused for a few minutes. Links and QR codes still work.'
            : 'Someone typed a wrong code three times, so this room has new words. Share the new code.',
        });
      },
    };
    this.signaling = new Signaling(code, this.myId, this.log, {
      query: () => {
        const host = this.door.hostToken ?? this.seat.hostToken;
        // In a 1-on-1 the joiner waits for the other side to make the room, however long that takes.
        return { mode: this.mode, ...(host ? { host } : {}), ...(only ? { wait: '1' } : {}) };
      },
      onMsg: (m) => onServerMsg(onServer, m),
      onFrame: (id, frame) => this.peers.get(id)?.onFrame(frame),
      // The relay route is judged when it opens: look again now the Worker reaches this device.
      onFramesTo: (id) => this.peers.get(id)?.link.update(),
    });
    this.frames = new FrameRoutes(this.signaling, {
      onFrame: (id, frame) => this.peers.get(id)?.onFrame(frame),
      onReach: (id) => this.peers.get(id)?.link.update(),
      // As the Worker's "left": without a direct link the session can't go on.
      onLost: (id) => {
        const p = this.peers.get(id);
        if (p && !p.direct) this.peers.gone(p);
      },
      note: (line) => this.log.add(line),
    });
    this.iceServers = this.signaling.iceServers;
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
        this.messages.renamed();
      }
    });
  }

  /** The person pressed Retry while the server was unreachable. */
  reconnect() {
    this.signaling?.reconnect();
  }

  signal(m: ClientMsg) {
    this.signaling?.send(m);
  }
  /** Bytes for `to` still waiting to leave on its relay route. */
  frameBacklog(to: string) {
    return this.frames?.backlog(to) ?? 0;
  }
  /** Can a session with `id` run over the encrypted relay (the Worker's, or an iroh relay)? Not offline. */
  relayFramesTo(id: string) {
    return this.frames?.reaches(id) ?? false;
  }
  /** One encrypted relay frame for a peer (ciphertext only). */
  signalFrame(to: string, frame: Uint8Array) {
    this.frames?.send(to, frame);
  }

  /** Plain text for "Copy debug info": how each connection is going, without anything secret. */
  report(): string {
    return formatReport({
      browser: browserInfo().ua,
      page: pageOrigin(),
      signaling: this.offline ? 'offline pairing' : (this.signaling?.state ?? 'closed'),
      role: this.door.hostToken ? 'host' : 'guest',
      waiting: this.door.waiting,
      peers: this.peers.all().map((p) => p.report()),
      log: this.log.lines(),
    });
  }

  /** Offline: the next payload to show the other device (empty if nothing is waiting). */
  offlineNext(): Promise<string> {
    return offlineNext(this.peers);
  }

  /** Offline: handles a payload scanned or pasted from the other device. Throws if it isn't one. */
  offlineAccept(text: string): Promise<string> {
    return offlineAccept(this.peers, text);
  }

  /** Is this device still in the room, as far as the server knows? */
  here(id: string) {
    return this.peers.here(id);
  }

  private fail(error: RoomError) {
    patch({ status: 'error', error });
    this.leave();
  }

  leave() {
    this.unwatch();
    this.messages.stop();
    this.signaling?.close();
    this.peers.closeAll();
    this.frames?.close();
  }

  holds(p: Peer): boolean {
    return this.door.holds(p);
  }
  hold(p: Peer) {
    this.door.hold(p);
  }
  wrongCode(p: Peer) {
    this.door.wrongCode(p);
  }
  gone(p: Peer, retry = true) {
    this.peers.gone(p, retry);
  }

  /** Test hook: the next incoming file chunk fails to store, as if this device's storage were full. */
  failNextWrite() {
    this.receiver.failNextWrite();
  }
  /** Test hook: drop connections (one, or all) as if the network failed, then start over. */
  drop(id?: string) {
    this.peers.drop(id);
  }
  /** Test hook: every direct link dies, and the sessions have to carry on over the relay. */
  cutDirect() {
    this.peers.cutDirect();
  }

  /** The person pressed Retry on a device that wouldn't connect: start that handshake over. */
  retryPeer(id: string) {
    this.peers.retry(id);
  }

  ready(p: Peer) {
    this.peers.dropGhosts(p);
    checkKeyChange(p.device!, (k) => !!this.peers.peerFor(k));
    keepVerifiedName(p.device!);
    const key = p.device!.key;
    patch((s) => ({
      joined: [...s.joined.filter((k) => k !== key), key],
      known: { ...s.known, [key]: p.device! },
    }));
    this.door.announce(p);
    this.sender.pump(key);
    void loadOutbox().then(() => this.waiting.flush(key));
    // The host's look reaches whoever just arrived (or came back) over the encrypted channel.
    if (useBloop.getState().host && !useBloop.getState().keyChanged[key])
      p.send({ t: 'decor', d: useBloop.getState().decor });
  }

  /** The devices a send goes to when nobody is picked. */
  targets(): string[] {
    return this.peers.targets();
  }

  sendText(body: string, keys = this.targets()) {
    this.messages.sendText(body, keys);
  }

  sendFiles(files: Outgoing[], keys = this.targets()) {
    return this.sender.sendFiles(files, keys);
  }

  /** A file is being prepared, or is on its way to a device that is here. */
  transferring(): boolean {
    return this.sender.transferring();
  }

  async onCtrl(p: Peer, m: Ctrl) {
    if (m.t === 'hi') return p.verifyHi(m);
    if (!p.device) return;
    if (this.door.defer(p, m)) return;
    const from = p.device.key;
    // A device whose key changed since it was verified is ignored until the person re-verifies it.
    if (useBloop.getState().keyChanged[from]) return;
    if (this.messages.onMsg(p, m)) return;
    if (m.t === 'game') return this.games.onMsg(from, m.g);
    if (m.t === 'bye') return this.peers.gone(p, false);
    await onTransferMsg(p, m, this.sender, this.receiver);
  }

  /** After re-checking the safety code of a device whose key changed: talk to it again. */
  trust(deviceKey: string, name: string) {
    trustNewKey(deviceKey, name);
    this.sender.pump(deviceKey);
  }

  /** One encrypted chunk of an incoming file. */
  onChunk(p: Peer, arriving: Arriving, chunk: Uint8Array): Promise<void> {
    return this.receiver.onChunk(p, arriving, chunk);
  }
}
