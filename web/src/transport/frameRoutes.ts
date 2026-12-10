import { irohRelays } from '../lib/env.ts';
import { IrohRelays, type RelayCard } from './iroh/irohRelays.ts';
import type { Signaling } from './signaling.ts';

export interface FrameRouteHooks {
  /** A sealed relay frame from a peer, whichever way it came. */
  onFrame(peerId: string, frame: Uint8Array): void;
  /** Frames can reach `peerId` another way now, or no longer can: judge its routes again. */
  onReach(peerId: string): void;
  /** Its iroh endpoint left the relay, and the Worker doesn't show it: as good as gone from the room. */
  onLost(peerId: string): void;
  note(line: string): void;
}

/**
 * Where the room's sealed relay frames go: through the Worker while it shows the device, else through
 * an iroh relay (item 70), for sessions without the Worker whose direct link fails. Each device's iroh
 * card travels sealed in the handshake; a device the Worker relays to is never met on an iroh relay.
 */
export class FrameRoutes {
  private readonly iroh?: IrohRelays;

  constructor(
    private readonly signaling: Signaling,
    hooks: FrameRouteHooks,
    urls = irohRelays(),
  ) {
    if (urls.length)
      this.iroh = new IrohRelays(urls, {
        onFrame: (id, f) => hooks.onFrame(id, f),
        // Later, not inside whatever asked `reaches`.
        onReach: (id) => queueMicrotask(() => hooks.onReach(id)),
        onLost: (id) => {
          if (signaling.framesTo(id)) return;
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

  /** A device's card, opened. It is used only while the Worker doesn't relay to that device. */
  meet(peerId: string, card: RelayCard) {
    this.iroh?.meet(peerId, card, !this.signaling.framesTo(peerId));
  }

  /** Can a relay frame reach device `id` now, either way? */
  reaches(id: string) {
    if (this.signaling.framesTo(id)) return true;
    if (!this.iroh) return false;
    // The Worker stopped showing it: go to the relays now (once; `onReach` says when they are up).
    this.iroh.connect(id);
    return this.iroh.reaches(id);
  }

  send(to: string, frame: Uint8Array) {
    if (this.signaling.framesTo(to)) this.signaling.frame(to, frame);
    else this.iroh?.send(to, frame);
  }

  /** Bytes for `to` not yet on their way. */
  backlog(to: string) {
    return this.signaling.framesTo(to) ? this.signaling.backlog : (this.iroh?.backlog(to) ?? 0);
  }

  forget(peerId: string) {
    this.iroh?.forget(peerId);
  }

  close() {
    this.iroh?.close();
  }
}
