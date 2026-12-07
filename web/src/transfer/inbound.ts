/**
 * The files arriving from one device. Their chunks share one data channel, and each chunk starts with
 * the 4-byte tag of the attempt it belongs to.
 */
import type { Incoming } from '../lib/transfer.ts';

export interface Arriving {
  readonly incoming: Incoming;
  /** The progress last reported to the sender, and when. */
  reported: number;
  reportedAt: number;
}

const tagKey = (frame: Uint8Array) => frame.subarray(0, 4).join(',');

export class Inbound {
  private byTag = new Map<string, Arriving>();

  add(tag: Uint8Array, incoming: Incoming): Arriving {
    this.drop(incoming.offer.id);
    const a = { incoming, reported: incoming.received, reportedAt: 0 };
    this.byTag.set(tagKey(tag), a);
    return a;
  }

  /** The file a chunk belongs to. Chunks of a finished or abandoned attempt belong to none. */
  of(frame: Uint8Array): Arriving | undefined {
    return frame.length < 4 ? undefined : this.byTag.get(tagKey(frame));
  }

  drop(id: string) {
    for (const [tag, a] of this.byTag) if (a.incoming.offer.id === id) this.byTag.delete(tag);
  }

  /** Bytes promised to files that are still arriving: storage they will need. */
  stillToCome(): number {
    let n = 0;
    for (const { incoming } of this.byTag.values()) n += incoming.offer.size - incoming.received;
    return n;
  }

  clear() {
    this.byTag.clear();
  }
}
