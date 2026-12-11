/**
 * Puts each sender's room messages back in the order it sent them. Public relays don't keep it: one
 * passed a handshake's PAKE, hello and card on as hello, PAKE, card, and the hello, read before the
 * key it is sealed with, was lost (item 9, relay.primal.net). A message one relay refuses can also come
 * later from another. Each message carries its sender's count (`n`, from 0 each session), sealed.
 *
 * A gap waits `gapMs` for what is missing, then goes on without it. From a sender not heard before,
 * a first message other than its very first waits `firstMs` for any sent before it; what comes from
 * before the one it starts with is dropped (sent before we were here, as a subscription that is live
 * only drops it: a relay that reconnects is sent the last few seconds again). One that comes after
 * its turn was given up is passed on at once (late beats lost), as is one without a count.
 */
export interface InOrderOptions {
  firstMs: number;
  gapMs: number;
}

interface Sender<T> {
  /** The count passed on next; unknown until the first wait ends. */
  next?: number;
  /** The count it started with: anything before it was sent before we were here. */
  first?: number;
  held: Map<number, T>;
  timer?: ReturnType<typeof setTimeout>;
}

export class InOrder<T> {
  private senders = new Map<string, Sender<T>>();

  constructor(
    private readonly deliver: (from: string, item: T) => void,
    private readonly o: InOrderOptions = { firstMs: 250, gapMs: 2_000 },
  ) {}

  push(from: string, n: unknown, item: T) {
    if (typeof n !== 'number' || !Number.isSafeInteger(n) || n < 0) return this.deliver(from, item);
    let s = this.senders.get(from);
    if (!s) this.senders.set(from, (s = { held: new Map() }));
    if (s.first !== undefined && n < s.first) return;
    if (s.next !== undefined && n < s.next) return this.deliver(from, item);
    if (s.held.has(n)) return;
    s.held.set(n, item);
    if (s.next === undefined) {
      // Its very first message: nothing can come before it.
      if (n !== 0) return this.wait(from, s, this.o.firstMs);
      s.next = s.first = 0;
    }
    this.flush(from, s);
  }

  close() {
    for (const s of this.senders.values()) clearTimeout(s.timer);
    this.senders.clear();
  }

  private flush(from: string, s: Sender<T>) {
    for (let item = s.held.get(s.next!); item !== undefined; item = s.held.get(s.next!)) {
      s.held.delete(s.next!);
      s.next!++;
      this.deliver(from, item);
    }
    clearTimeout(s.timer);
    s.timer = undefined;
    if (s.held.size) this.wait(from, s, this.o.gapMs);
  }

  private wait(from: string, s: Sender<T>, ms: number) {
    if (s.timer) return;
    s.timer = setTimeout(() => {
      s.timer = undefined;
      // Go on from the first that came: what is missing before it is given up.
      s.next = Math.min(...s.held.keys());
      s.first ??= s.next;
      this.flush(from, s);
    }, ms);
  }
}
