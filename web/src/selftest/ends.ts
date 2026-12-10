/**
 * One end of the self-test: its own sockets to the room's signaling backends (the same mix a room
 * uses: the Worker, Nostr relays, trackers) and its own iroh relay session, like a separate device.
 */
import type { RoomCode, ServerMsg } from '@bloop/shared';
import { irohRelays } from '../lib/env.ts';
import { pickSocket } from '../transport/signaling.ts';
import type { SignalSocket } from '../transport/signalSocket.ts';
import { IrohRelays, type RelayCard } from '../transport/iroh/irohRelays.ts';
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
  private iroh?: IrohRelays;
  private seen = new Map<Kind, ServerMsg>();
  private waiting = new Map<Kind, (m: ServerMsg) => void>();

  constructor(code: RoomCode, mode: 'create' | 'join') {
    this.socket = pickSocket(code, this.id, () => ({ mode }));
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

  /** The other end's card: frames go through the iroh relay to it when signaling can't carry them. */
  meet(other: End, card: RelayCard) {
    this.iroh?.meet(other.id, card, !this.viaSignal(other));
  }

  /** Does the signaling socket carry frames to `to` (the Worker shows it)? */
  private viaSignal(to: End) {
    return this.socket.framesTo ? this.socket.framesTo(to.id) : this.socket.frames;
  }

  frame(to: End, frame: Uint8Array) {
    if (this.viaSignal(to)) return this.socket.send(wrap(to.id, frame));
    this.iroh?.connect(to.id);
    this.iroh?.send(to.id, frame);
  }

  /** Bytes for `to` not yet on their way. */
  backlogTo(to: End) {
    return this.viaSignal(to) ? this.socket.backlog : (this.iroh?.backlog(to.id) ?? 0);
  }

  close() {
    this.iroh?.close();
    this.socket.close();
  }
}
