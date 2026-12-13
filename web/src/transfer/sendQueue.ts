/**
 * The files waiting to go to each device, a few of them on their way at once. A file stays here until it
 * is confirmed or has failed, so a reconnect picks it up again. Pure: no connections, no UI.
 */

/**
 * How many files go to one device at the same time. Enough that small files don't each wait out a
 * round trip; few enough that the memory used for them stays small.
 */
export const AT_ONCE = 4;

/** Files up to this size are "small": each costs mostly round trips, and holds almost no memory. */
export const SMALL_BYTES = 1024 * 1024;

/** How many small files go at the same time when nothing bigger is on its way. */
export const SMALL_AT_ONCE = 16;

/** The connection an attempt runs on. Once it has closed, the file is free to be taken again. */
export interface Carrier {
  readonly closed: boolean;
}

interface Job {
  offer: { id: string; size: number };
}

export interface Queued<J> {
  readonly job: J;
  /** The connection sending it now. */
  by?: Carrier;
  /** What the receiver last said it has stored. */
  bytes: number;
}

const going = (e: Queued<unknown>) => !!e.by && !e.by.closed;

export class SendQueue<J extends Job> {
  private lists = new Map<string, Queued<J>[]>();

  add(key: string, job: J) {
    this.lists.set(key, [...(this.lists.get(key) ?? []), { job, bytes: 0 }]);
  }

  /** The next file to start on this connection, if there is room for one. */
  take(key: string, by: Carrier): Queued<J> | undefined {
    const list = this.lists.get(key) ?? [];
    const busy = list.filter(going);
    if (busy.length >= SMALL_AT_ONCE) return;
    // The same file asked for twice goes one attempt at a time: answers are matched by its id.
    const next = list.find((e) => !going(e) && !busy.some((b) => b.job.offer.id === e.job.offer.id));
    if (!next) return;
    // Past AT_ONCE, only small files join other small files.
    const small = (e: Queued<J>) => e.job.offer.size <= SMALL_BYTES;
    if (busy.length >= AT_ONCE && !(small(next) && busy.every(small))) return;
    next.by = by;
    return next;
  }

  /**
   * "Send this first": these files move ahead of every other waiting file, in their order, so the
   * next free place goes to them. Files already on their way stay in front and carry on.
   */
  first(key: string, ids: ReadonlySet<string>) {
    const list = this.lists.get(key);
    if (!list) return;
    const picked = (e: Queued<J>) => !going(e) && ids.has(e.job.offer.id);
    const rest = list.filter((e) => !picked(e));
    const at = rest.findIndex((e) => !going(e));
    const cut = at < 0 ? rest.length : at;
    this.lists.set(key, [...rest.slice(0, cut), ...list.filter(picked), ...rest.slice(cut)]);
  }

  /** The attempt stopped without an answer: the file stays queued. */
  release(e: Queued<J>, by: Carrier) {
    if (e.by === by) e.by = undefined;
  }

  /** Confirmed, refused, cancelled or failed: it leaves the queue. */
  finish(key: string, e: Queued<J>) {
    const rest = (this.lists.get(key) ?? []).filter((x) => x !== e);
    if (rest.length) this.lists.set(key, rest);
    else this.lists.delete(key);
  }

  /** The oldest unfinished file: the one whose progress is shown, and that Cancel stops. */
  head(key: string): J | undefined {
    return this.lists.get(key)?.[0].job;
  }

  progress(key: string, id: string, bytes: number) {
    const e = this.lists.get(key)?.find((x) => x.job.offer.id === id);
    if (e) e.bytes = bytes;
  }

  /** How far the oldest file has got (0 to 1), or nothing if it hasn't moved yet. */
  fraction(key: string): number | undefined {
    const e = this.lists.get(key)?.[0];
    return e?.bytes ? e.bytes / Math.max(1, e.job.offer.size) : undefined;
  }

  /** The devices that still have files coming to them. */
  keys(): string[] {
    return [...this.lists.keys()];
  }
}
