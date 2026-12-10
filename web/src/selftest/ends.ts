/** One end of the self-test: its own socket to the room server, like a separate device. */
import type { ClientMsg, ServerMsg } from '@bloop/shared';
import { workerSocket, type SignalSocket } from '../transport/signalSocket.ts';
import { unwrap, wrap } from '../lib/relayChannel.ts';
import type { Relay } from '../lib/offline.ts';

type Kind = ServerMsg['t'];

export class End {
  readonly id = crypto.randomUUID();
  /** Handshake messages from the other end. */
  onRelay: (data: Relay) => void = () => {};
  /** Encrypted frames from the other end. */
  onFrame: (frame: Uint8Array) => void = () => {};
  private socket: SignalSocket;
  private seen = new Map<Kind, ServerMsg>();
  private waiting = new Map<Kind, (m: ServerMsg) => void>();

  constructor(room: string, mode: 'create' | 'join') {
    this.socket = workerSocket(room, this.id, { mode });
    this.socket.onMessage = (data) => {
      if (typeof data !== 'string') {
        const u = unwrap(new Uint8Array(data));
        if (u) this.onFrame(u.frame);
        return;
      }
      const m = JSON.parse(data) as ServerMsg;
      if (m.t === 'relay') return this.onRelay(m.data as Relay);
      this.seen.set(m.t, m);
      this.waiting.get(m.t)?.(m);
    };
  }

  /** The server's first message of this kind. */
  next<T extends Kind>(kind: T): Promise<Extract<ServerMsg, { t: T }>> {
    return new Promise((resolve) => {
      const done = (m: ServerMsg) => resolve(m as Extract<ServerMsg, { t: T }>);
      const have = this.seen.get(kind);
      if (have) done(have);
      else this.waiting.set(kind, done);
    });
  }

  relay(to: End, data: Relay) {
    this.socket.send(JSON.stringify({ t: 'relay', to: to.id, data } satisfies ClientMsg));
  }

  frame(to: End, frame: Uint8Array) {
    this.socket.send(wrap(to.id, frame));
  }

  get backlog() {
    return this.socket.backlog;
  }

  close() {
    this.socket.close();
  }
}
