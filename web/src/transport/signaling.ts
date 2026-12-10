import type { ClientMsg, RoomCode, ServerMsg } from '@bloop/shared';
import { SIGNAL_HTTP, nostrRelays, trackers } from '../lib/env.ts';
import { unwrap, wrap } from '../lib/relayChannel.ts';
import { patch, useBloop } from '../store.ts';
import type { ConnectionLog } from './connectionLog.ts';
import { mixSocket, type MixPart } from './mixSocket.ts';
import { nostrSocket, trackerSocket, workerSocket, type SignalSocket } from './signalSocket.ts';

const FALLBACK_ICE: RTCIceServer[] = [{ urls: 'stun:stun.cloudflare.com:3478' }];

export interface SignalingHooks {
  /** Sent with every (re)connect. */
  query(): Record<string, string>;
  onMsg(m: ServerMsg): void;
  /** An encrypted relay frame from a peer (ciphertext only). */
  onFrame(peerId: string, frame: Uint8Array): void;
  /** Relay frames can reach this device now (the Worker showed it after Nostr or a tracker did). */
  onFramesTo(peerId: string): void;
}

/** The Worker, and Nostr relays and trackers when some are set, all at once: whichever reaches the others. */
function pickSocket(code: RoomCode, id: string, query: () => Record<string, string>) {
  const parts: MixPart[] = [
    { backend: { name: 'worker', frames: true }, open: (q) => workerSocket(code.nameplate, id, q) },
  ];
  const relays = nostrRelays();
  if (relays.length)
    parts.push({
      backend: { name: 'nostr', frames: false },
      open: (q) => nostrSocket(code, id, q, relays),
    });
  const swarm = trackers();
  if (swarm.length)
    parts.push({
      backend: { name: 'tracker', frames: false },
      open: (q) => trackerSocket(code, id, q, swarm),
    });
  return parts.length === 1 ? workerSocket(code.nameplate, id, query) : mixSocket(parts, query);
}

/** With no relay credentials this soon after the room opens, the Worker isn't carrying it: public STUN. */
const ICE_AFTER_OPEN_MS = 3_000;

/** The room's connection to the signaling server: its messages, relay frames, and the ICE servers it hands out. */
export class Signaling {
  readonly iceServers: Promise<RTCIceServer[]>;
  private resolveIce!: (s: RTCIceServer[]) => void;
  private iceRequested = false;
  private socket: SignalSocket;

  constructor(
    code: RoomCode,
    id: string,
    private readonly log: ConnectionLog,
    private readonly hooks: SignalingHooks,
  ) {
    // Relay credentials need the token the room hands to its members; without one, fall back to public STUN.
    this.iceServers = new Promise((resolve) => {
      this.resolveIce = resolve;
      setTimeout(() => resolve(FALLBACK_ICE), 15_000);
    });
    this.socket = pickSocket(code, id, () => hooks.query());
    // Without a server there are no relay credentials to fetch: public STUN it is.
    if (!this.socket.frames) this.resolveIce(FALLBACK_ICE);
    this.socket.onFramesTo = (peerId) => hooks.onFramesTo(peerId);
    this.socket.onOpen = () => log.add('signaling open');
    this.socket.onError = () => log.add('signaling error');
    this.socket.onMessage = (data) => {
      if (typeof data === 'string') this.onMsg(JSON.parse(data));
      else {
        const u = unwrap(new Uint8Array(data));
        if (u) hooks.onFrame(u.peerId, u.frame);
      }
    };
    this.socket.onClose = (code) => {
      log.add(`signaling closed (${code})`);
      if (useBloop.getState().status === 'open') patch({ status: 'connecting' });
    };
  }

  private onMsg(m: ServerMsg) {
    // Relayed messages are logged by the peer they are for.
    if (m.t !== 'relay') {
      const about = m.t === 'error' ? m.code : 'id' in m ? m.id.slice(0, 8) : '';
      this.log.add(`server: ${m.t} ${about}`.trimEnd());
    }
    // In the room with no relay credentials: none come if the Worker isn't connected; else give it a moment.
    if (m.t === 'peers' && !this.iceRequested) {
      if (this.socket.framesOpen === false) this.resolveIce(FALLBACK_ICE);
      else setTimeout(() => !this.iceRequested && this.resolveIce(FALLBACK_ICE), ICE_AFTER_OPEN_MS);
    }
    if (m.t !== 'ice-token') return this.hooks.onMsg(m);
    if (this.iceRequested) return;
    this.iceRequested = true;
    fetch(`${SIGNAL_HTTP}/ice`, { headers: { authorization: `Bearer ${m.token}` } })
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(String(r.status)))))
      .then(this.resolveIce, () => this.resolveIce(FALLBACK_ICE));
  }

  send(m: ClientMsg) {
    this.socket.send(JSON.stringify(m));
  }

  /** One encrypted relay frame for a peer (ciphertext only). */
  frame(to: string, frame: Uint8Array) {
    this.socket.send(wrap(to, frame));
  }

  /** Bytes still waiting to leave. */
  get backlog() {
    return this.socket.backlog;
  }

  get state() {
    return this.socket.state;
  }

  /** Does the signaling route carry the encrypted relay? */
  get frames() {
    return this.socket.frames;
  }

  /** Can a relay frame reach device `id` now? */
  framesTo(id: string) {
    return this.socket.framesTo?.(id) ?? this.socket.frames;
  }

  /** The person pressed Retry while the server was unreachable. */
  reconnect() {
    this.socket.reconnect();
  }

  close() {
    this.socket.close();
  }
}
