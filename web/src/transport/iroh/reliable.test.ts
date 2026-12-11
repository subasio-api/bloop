import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ACK, DATA, ReliableStream } from './reliable.ts';

/** Two streams joined by a network that delivers in order (as the relay does) unless `drop` says no. */
function pair(drop: (d: Uint8Array, from: 'a' | 'b') => boolean = () => false, options = {}) {
  const got: Record<'a' | 'b', Uint8Array[]> = { a: [], b: [] };
  const wire: Record<'a' | 'b', number> = { a: 0, b: 0 };
  const queue: { to: 'a' | 'b'; d: Uint8Array }[] = [];
  const link = (from: 'a' | 'b') => (d: Uint8Array) => {
    wire[from]++;
    if (!drop(d, from)) queue.push({ to: from === 'a' ? 'b' : 'a', d: d.slice() });
  };
  const s = {
    a: new ReliableStream(link('a'), (m) => got.a.push(m), options),
    b: new ReliableStream(link('b'), (m) => got.b.push(m), options),
  };
  /** Delivers everything in flight, including what that causes. */
  const flush = () => {
    while (queue.length) {
      const { to, d } = queue.shift()!;
      s[to].receive(d);
    }
  };
  return { s, got, wire, flush, queue };
}

const bytes = (n: number, seed = 1) => Uint8Array.from({ length: n }, (_, i) => (i * 31 + seed) & 0xff);

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('ReliableStream', () => {
  it('carries messages in order, splitting big ones and joining them again', () => {
    const { s, got, flush } = pair(undefined, { maxDatagram: 100 });
    const msgs = [bytes(5), bytes(0), bytes(250, 2), bytes(90, 3), bytes(1000, 4)];
    for (const m of msgs) s.a.send(m);
    flush();
    expect(got.b).toEqual(msgs);
    expect(s.a.backlog).toBe(0);
  });

  it('holds back what is beyond the window until acknowledgements come', () => {
    const { s, queue, flush } = pair(undefined, { maxDatagram: 20, window: 3 });
    s.a.send(bytes(100)); // 10 packets of 10 bytes
    expect(queue.length).toBe(3);
    expect(s.a.backlog).toBe(100);
    flush();
    expect(s.a.backlog).toBe(0);
  });

  it('retries a first message soon: the other device may not have been on the relay yet', () => {
    let away = true;
    const { s, got, flush } = pair((_, from) => from === 'a' && away);
    const hello = bytes(30);
    s.a.send(hello);
    flush();
    away = false;
    vi.advanceTimersByTime(249);
    flush();
    expect(got.b).toEqual([]);
    vi.advanceTimersByTime(1);
    flush();
    expect(got.b).toEqual([hello]);
  });

  it('once acknowledged, waits the whole timeout before sending again', () => {
    let lose = false;
    const { s, got, flush } = pair((d, from) => from === 'a' && d[0] === DATA && lose);
    s.a.send(bytes(10));
    flush();
    lose = true;
    const later = bytes(20, 7);
    s.a.send(later);
    flush();
    lose = false;
    vi.advanceTimersByTime(1499);
    flush();
    expect(got.b).toHaveLength(1);
    vi.advanceTimersByTime(1);
    flush();
    expect(got.b).toEqual([bytes(10), later]);
  });

  it('sends again from the first lost packet when nothing moves', () => {
    let dropped = 0;
    const seq = (d: Uint8Array) => new DataView(d.buffer, d.byteOffset).getUint32(5);
    // The relay drops the 2nd and 3rd data packets once (its queue was full).
    const { s, got, flush } = pair(
      (d, from) => from === 'a' && d[0] === DATA && [1, 2].includes(seq(d)) && dropped++ < 2,
      { maxDatagram: 20, window: 4, rtoMs: 100 },
    );
    const m = bytes(70);
    s.a.send(m);
    flush();
    expect(got.b).toEqual([]);
    vi.advanceTimersByTime(100);
    flush();
    expect(got.b).toEqual([m]);
    expect(s.a.backlog).toBe(0);
  });

  it('gets through when acknowledgements are lost too, backing off while it waits', () => {
    let acksLost = 3;
    const { s, got, flush, wire } = pair((d) => d[0] === ACK && acksLost-- > 0, { rtoMs: 100, maxRtoMs: 400 });
    const m = bytes(50);
    s.a.send(m);
    flush();
    expect(got.b).toEqual([m]); // delivered once, though its acknowledgement was lost
    vi.advanceTimersByTime(100);
    flush(); // repeat dropped by b, its new ack lost too
    vi.advanceTimersByTime(200);
    flush();
    expect(s.a.backlog).toBe(50);
    vi.advanceTimersByTime(400);
    flush();
    expect(s.a.backlog).toBe(0);
    expect(got.b).toEqual([m]);
    expect(wire.a).toBe(4);
  });

  it('resends at once when the socket comes back', () => {
    let down = true;
    const { s, got, flush } = pair((_, from) => from === 'a' && down, { rtoMs: 10_000 });
    s.a.send(bytes(10));
    flush();
    down = false;
    s.a.resend();
    flush();
    expect(got.b).toEqual([bytes(10)]);
  });

  it('starts over with a restarted sender, and ignores the middle of a stream it never saw start', () => {
    const { s, got, flush } = pair();
    s.a.send(bytes(3));
    flush();
    // a's device reloads: a new stream from sequence 0 is taken.
    const fresh = new ReliableStream((d) => s.b.receive(d), () => {});
    fresh.send(bytes(4, 9));
    expect(got.b).toEqual([bytes(3), bytes(4, 9)]);
    // A stale packet (sequence 5) of a stream b never saw start is dropped without an answer.
    const stale = new Uint8Array(12);
    const v = new DataView(stale.buffer);
    v.setUint32(1, 12345);
    v.setUint32(5, 5);
    stale[9] = 1;
    s.b.receive(stale);
    expect(got.b.length).toBe(2);
  });

  it('ignores acknowledgements for another stream or beyond what was sent', () => {
    const sent: Uint8Array[] = [];
    const a = new ReliableStream((d) => sent.push(d), () => {});
    a.send(bytes(10));
    const ack = (stream: number, next: number) => {
      const d = new Uint8Array(9);
      d[0] = ACK;
      new DataView(d.buffer).setUint32(1, stream);
      new DataView(d.buffer).setUint32(5, next);
      return d;
    };
    a.receive(ack(a.id + 1, 1));
    a.receive(ack(a.id, 5));
    expect(a.backlog).toBe(10);
    a.receive(ack(a.id, 1));
    expect(a.backlog).toBe(0);
    a.close();
  });

  it('stops its timer and sends nothing after close', () => {
    const sent: Uint8Array[] = [];
    const a = new ReliableStream((d) => sent.push(d), () => {}, { rtoMs: 10 });
    a.send(bytes(10));
    a.close();
    vi.advanceTimersByTime(1000);
    a.send(bytes(10));
    expect(sent.length).toBe(1);
    expect(vi.getTimerCount()).toBe(0);
  });
});
