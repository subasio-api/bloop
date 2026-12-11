import { irohRelays } from '../lib/env.ts';
import { IrohRelays, type RelayCard } from './iroh/irohRelays.ts';

export interface FrameRouteHooks {
  /** A sealed relay frame from a peer. */
  onFrame(peerId: string, frame: Uint8Array): void;
  /** Frames can reach `peerId` now, or no longer can: judge its routes again. */
  onReach(peerId: string): void;
  /** Its iroh endpoint left the relay: as good as gone from the room. */
  onLost(peerId: string): void;
  note(line: string): void;
}

/**
 * Where the room's sealed relay frames go: through an iroh relay (item 70), for sessions whose direct
 * link fails or hasn't opened yet. Each device's iroh card travels sealed in the handshake.
 */
export class FrameRoutes {
  private readonly iroh?: IrohRelays;

  constructor(hooks: FrameRouteHooks, urls = irohRelays()) {
    if (urls.length)
      this.iroh = new IrohRelays(urls, {
        onFrame: (id, f) => hooks.onFrame(id, f),
        // Later, not inside whatever asked `reaches`.
        onReach: (id) => queueMicrotask(() => hooks.onReach(id)),
        onLost: (id) => {
          hooks.onReach(id);
          hooks.onLost(id);
        },
        note: (line) => hooks.note(line),
      });
  }

  /** What to tell other devices about the iroh relay, if there is one. */
  get card(): RelayCard | undefined {
    return this.iroh?.card;
  }

  /** A device's card, opened: go to the relays it needs now. */
  meet(peerId: string, card: RelayCard) {
    this.iroh?.meet(peerId, card, true);
  }

  /** Can a relay frame reach device `id` now? */
  reaches(id: string) {
    if (!this.iroh) return false;
    // Once (`onReach` says when the relays are up).
    this.iroh.connect(id);
    return this.iroh.reaches(id);
  }

  send(to: string, frame: Uint8Array) {
    this.iroh?.send(to, frame);
  }

  /** Bytes for `to` not yet on their way. */
  backlog(to: string) {
    return this.iroh?.backlog(to) ?? 0;
  }

  forget(peerId: string) {
    this.iroh?.forget(peerId);
  }

  close() {
    this.iroh?.close();
  }
}
