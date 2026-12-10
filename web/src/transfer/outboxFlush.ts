import type { Outbox } from './outbox.ts';
import type { Outgoing } from './outgoing.ts';

/**
 * Hands the files waiting for a person to the sender once their device is here. A parcel leaves the
 * waiting list only when the sender settles it, so a reload or a dropped connection keeps it waiting.
 */
export class Flusher {
  /** Parcels already with the sender this session: coming back must not send them twice. */
  private handed = new Set<string>();

  constructor(
    private outbox: Outbox,
    private send: (file: Outgoing, key: string, settled: () => void) => void,
    /** Devices that must not get files now (their key changed). */
    private blocked: (key: string) => boolean = () => false,
  ) {}

  /** The device with this key is connected: send what is waiting for it. */
  async flush(key: string) {
    if (this.blocked(key)) return;
    for (const p of this.outbox.for(key)) {
      if (this.handed.has(p.id)) continue;
      this.handed.add(p.id);
      const file = await this.outbox.file(p);
      if (!file) continue;
      this.send(file, key, () => {
        this.handed.delete(p.id);
        void this.outbox.remove(p.id);
      });
    }
  }
}
