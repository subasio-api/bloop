import type { KnockSource } from '../transport/presenceStatus.ts';
import type { Outbox } from './outbox.ts';

type SetKnock = (key: string, since: number | undefined, source: KnockSource) => void;

/**
 * Files queued for someone on this device knock for them: their device shows Incoming (and notifies
 * from the tray) until the files have gone or are cancelled. The knock says since when the oldest has
 * waited, in seconds; it lives inside the fixed-size sealed presence record, so it adds no metadata.
 * Returns the unsubscribe.
 */
export function knockForQueued(outbox: Outbox, setKnock: SetKnock): () => void {
  let knocking = new Set<string>();
  const update = () => {
    const now = new Set(outbox.people());
    for (const key of now) {
      const oldest = Math.min(...outbox.for(key).map((p) => p.added));
      setKnock(key, Math.floor(oldest / 1000), 'queued');
    }
    for (const key of knocking) if (!now.has(key)) setKnock(key, undefined, 'queued');
    knocking = now;
  };
  update();
  return outbox.onChange(update);
}
