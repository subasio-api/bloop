import type { Ctrl } from './ctrl.ts';
import { REROUTED } from './link.ts';

export type WaitKind = 'accept' | 'result';

/**
 * Sender side: the receiver's answers about each file (accept, then a result), matched with whoever
 * waits for them. An answer may come before anyone waits, and a route change ends every wait so the
 * offer can be made again on the new route.
 */
export class FileWaits {
  /** Files the receiver has paused. */
  readonly paused = new Set<string>();
  /** Files this device cancelled while sending. */
  readonly aborted = new Set<string>();
  /** Answers that arrived before anyone waited for them (a receiver can give up mid-transfer). */
  private early = new Map<string, Ctrl>();
  private waiters = new Map<string, { resolve: (m: Ctrl) => void; reject: (e: Error) => void }>();
  private closed = false;

  /** `rerouted`: the peer calls each of these when its route changes. */
  constructor(private readonly rerouted: Set<() => void>) {}

  hasEarly(id: string, kind: WaitKind) {
    return this.early.has(`${id}:${kind}`);
  }

  /** A fresh offer starts from a clean slate. */
  forget(id: string) {
    this.early.delete(`${id}:accept`);
    this.early.delete(`${id}:result`);
  }

  wait(id: string, kind: WaitKind): Promise<Ctrl> {
    return new Promise((resolve, reject) => {
      if (this.closed) return reject(new Error('closed'));
      const slot = `${id}:${kind}`;
      const seen = this.early.get(slot);
      if (seen) {
        this.early.delete(slot);
        return resolve(seen);
      }
      // A new route means the offer may have been lost with the old one: stop waiting and offer again.
      const moved = () => {
        this.rerouted.delete(moved);
        this.waiters.delete(slot);
        reject(new Error(REROUTED));
      };
      this.rerouted.add(moved);
      this.waiters.set(slot, {
        resolve: (m) => {
          this.rerouted.delete(moved);
          resolve(m);
        },
        reject,
      });
    });
  }

  resolve(id: string, kind: WaitKind, m: Ctrl) {
    const slot = `${id}:${kind}`;
    // A result that arrives while we still wait for "accept" means the receiver refused the file.
    const key =
      !this.waiters.has(slot) && kind === 'result' && this.waiters.has(`${id}:accept`)
        ? `${id}:accept`
        : slot;
    const w = this.waiters.get(key);
    if (!w) {
      this.early.set(slot, m);
      return;
    }
    this.waiters.delete(key);
    w.resolve(m);
  }

  /** The connection closed: every wait ends with an error, and no new one starts. */
  close() {
    this.closed = true;
    for (const w of this.waiters.values()) w.reject(new Error('closed'));
    this.waiters.clear();
  }
}
