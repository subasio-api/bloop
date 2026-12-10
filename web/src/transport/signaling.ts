import type { ClientMsg, RoomCode, ServerMsg } from '@bloop/shared';
import { nostrRelays, trackers } from '../lib/env.ts';
import { PUBLIC_STUN } from '../lib/publicStun.ts';
import { unwrap, wrap } from '../lib/relayChannel.ts';
import { patch, useBloop } from '../store.ts';
import type { ConnectionLog } from './connectionLog.ts';
import { mixSocket, type MixPart } from './mixSocket.ts';
import { nostrSocket, trackerSocket, workerSocket, type SignalSocket } from './signalSocket.ts';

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
export function pickSocket(code: RoomCode, id: string, query: () => Record<string, string>) {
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

/** The room's connection to the signaling server: its messages and relay frames; WebRTC uses fixed public STUN. */
export class Signaling {
  readonly iceServers: Promise<RTCIceServer[]> = Promise.resolve(PUBLIC_STUN);
  private socket: SignalSocket;

  constructor(
    code: RoomCode,
    id: string,
    private readonly log: ConnectionLog,
    private readonly hooks: SignalingHooks,
  ) {
    this.socket = pickSocket(code, id, () => hooks.query());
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
    // The Worker's relay credentials (`ice-token`) are not used: WebRTC asks public STUN only.
    if (m.t !== 'ice-token') this.hooks.onMsg(m);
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
