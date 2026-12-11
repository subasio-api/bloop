/**
 * One end of the self-test: its own signaling socket (the Nostr relays a room uses) and its own iroh
 * relay session, like a separate device.
 */
import type { RoomCode, ServerMsg } from '@bloop/shared';
import { irohRelays } from '../lib/env.ts';
import { openSignal } from '../transport/signaling.ts';
import type { SignalSocket } from '../transport/signalSocket.ts';
import { IrohRelays, type RelayCard } from '../transport/iroh/irohRelays.ts';
import type { Relay } from '../lib/offline.ts';

type Kind = ServerMsg['t'];

export class End {
  readonly id = crypto.randomUUID();
  /** Handshake messages from the other end. */
  onRelay: (data: Relay) => void = () => {};
  /** Encrypted frames from the other end. */
  onFrame: (frame: Uint8Array) => void = () => {};
  private socket: SignalSocket;
  private iroh?: IrohRelays;
  private seen = new Map<Kind, ServerMsg>();
  private waiting = new Map<Kind, (m: ServerMsg) => void>();

  constructor(code: RoomCode, mode: 'create' | 'join') {
    this.socket = openSignal(code, this.id, () => ({ mode }));
    this.socket.onMessage = (data) => {
      const m = JSON.parse(data) as ServerMsg;
      if (m.t === 'relay') return this.onRelay(m.data as Relay);
      this.seen.set(m.t, m);
      this.waiting.get(m.t)?.(m);
    };
    const urls = irohRelays();
    if (urls.length)
      this.iroh = new IrohRelays(urls, {
        onFrame: (_from, frame) => this.onFrame(frame),
        onReach: () => {},
        onLost: () => {},
        note: () => {},
      });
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
    this.socket.send(JSON.stringify({ t: 'relay', to: to.id, data }));
  }

  /** Where this end listens on an iroh relay, to tell the other end (sealed). */
  get card(): RelayCard | undefined {
    return this.iroh?.card;
  }

  /** The other end's card: frames go through the iroh relay to it. */
  meet(other: End, card: RelayCard) {
    this.iroh?.meet(other.id, card, true);
  }

  frame(to: End, frame: Uint8Array) {
    this.iroh?.connect(to.id);
    this.iroh?.send(to.id, frame);
  }

  /** Bytes for `to` not yet on their way. */
  backlogTo(to: End) {
    return this.iroh?.backlog(to.id) ?? 0;
  }

  close() {
    this.iroh?.close();
    this.socket.close();
  }
}
