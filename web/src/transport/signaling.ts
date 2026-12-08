import PartySocket from 'partysocket';
import type { ClientMsg, ServerMsg } from '@bloop/shared';
import { SIGNAL_HOST, SIGNAL_HTTP, SIGNAL_WS_PROTOCOL } from '../lib/env.ts';
import { unwrap, wrap } from '../lib/relayChannel.ts';
import { patch, useBloop } from '../store.ts';
import type { ConnectionLog } from './connectionLog.ts';

const FALLBACK_ICE: RTCIceServer[] = [{ urls: 'stun:stun.cloudflare.com:3478' }];
const STATES = ['connecting', 'open', 'closing', 'closed'];

export interface SignalingHooks {
  /** Sent with every (re)connect. */
  query(): Record<string, string>;
  onMsg(m: ServerMsg): void;
  /** An encrypted relay frame from a peer (ciphertext only). */
  onFrame(peerId: string, frame: Uint8Array): void;
}

/** The room's connection to the signaling server: its messages, relay frames, and the ICE servers it hands out. */
export class Signaling {
  readonly iceServers: Promise<RTCIceServer[]>;
  private resolveIce!: (s: RTCIceServer[]) => void;
  private iceRequested = false;
  private socket: PartySocket;

  constructor(
    room: string,
    id: string,
    private readonly log: ConnectionLog,
    private readonly hooks: SignalingHooks,
  ) {
    // Relay credentials need the token the room hands to its members; without one, fall back to public STUN.
    this.iceServers = new Promise((resolve) => {
      this.resolveIce = resolve;
      setTimeout(() => resolve(FALLBACK_ICE), 15_000);
    });
    this.socket = new PartySocket({
      host: SIGNAL_HOST,
      protocol: SIGNAL_WS_PROTOCOL,
      party: 'room',
      room,
      id,
      query: () => hooks.query(),
    });
    this.socket.binaryType = 'arraybuffer';
    this.socket.addEventListener('open', () => log.add('signaling open'));
    this.socket.addEventListener('error', () => log.add('signaling error'));
    this.socket.addEventListener('message', (e) => {
      if (typeof e.data === 'string') this.onMsg(JSON.parse(e.data));
      else {
        const u = unwrap(new Uint8Array(e.data as ArrayBuffer));
        if (u) hooks.onFrame(u.peerId, u.frame);
      }
    });
    this.socket.addEventListener('close', (e) => {
      log.add(`signaling closed (${e.code})`);
      if (useBloop.getState().status === 'open') patch({ status: 'connecting' });
    });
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
    return this.socket.bufferedAmount;
  }

  get state() {
    return STATES[this.socket.readyState];
  }

  /** The person pressed Retry while the server was unreachable. */
  reconnect() {
    this.socket.reconnect();
  }

  close() {
    this.socket.close();
  }
}
