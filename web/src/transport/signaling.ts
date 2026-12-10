import type { ClientMsg, RoomCode, ServerMsg } from '@bloop/shared';
import { SIGNAL_HTTP, nostrRelays, trackers } from '../lib/env.ts';
import { unwrap, wrap } from '../lib/relayChannel.ts';
import { patch, useBloop } from '../store.ts';
import type { ConnectionLog } from './connectionLog.ts';
import { nostrSocket, trackerSocket, workerSocket, type SignalSocket } from './signalSocket.ts';

const FALLBACK_ICE: RTCIceServer[] = [{ urls: 'stun:stun.cloudflare.com:3478' }];

export interface SignalingHooks {
  /** Sent with every (re)connect. */
  query(): Record<string, string>;
  onMsg(m: ServerMsg): void;
  /** An encrypted relay frame from a peer (ciphertext only). */
  onFrame(peerId: string, frame: Uint8Array): void;
}

/** Nostr relays or trackers if some are set (one at a time until item 66 runs them together), else the Worker. */
function pickSocket(code: RoomCode, id: string, query: () => Record<string, string>) {
  const relays = nostrRelays();
  if (relays.length) return nostrSocket(code, id, query, relays);
  const swarm = trackers();
  if (swarm.length) return trackerSocket(code, id, query, swarm);
  return workerSocket(code.nameplate, id, query);
}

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

  /** The person pressed Retry while the server was unreachable. */
  reconnect() {
    this.socket.reconnect();
  }

  close() {
    this.socket.close();
  }
}
