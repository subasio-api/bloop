import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ACK, DATA, ReliableStream, type StreamOptions } from './reliable.ts';

type Side = 'a' | 'b';
const seqOf = (d: Uint8Array) => new DataView(d.buffer, d.byteOffset).getUint32(5);

/** Two streams joined by a network that delivers in order (as the relay does) unless `drop` says no. */
function pair(drop: (d: Uint8Array, from: Side) => boolean = () => false, options: Partial<StreamOptions> = {}) {
  const got: Record<Side, Uint8Array[]> = { a: [], b: [] };
  const wire: Record<Side, number> = { a: 0, b: 0 };
  const queue: { to: Side; d: Uint8Array }[] = [];
  const link = (from: Side) => (d: Uint8Array) => {
    wire[from]++;
    if (!drop(d, from)) queue.push({ to: from === 'a' ? 'b' : 'a', d: d.slice() });
  };
  const o = { now: () => Date.now(), ...options };
  const s = {
    a: new ReliableStream(link('a'), (m) => got.a.push(m), o),
    b: new ReliableStream(link('b'), (m) => got.b.push(m), o),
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
    const { s, queue, flush } = pair(undefined, { maxDatagram: 20, initial: 3 });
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

  it('once a round trip was measured, waits the timeout it gives (never under the minimum)', () => {
    let lose = false;
    const { s, got, flush } = pair((d, from) => from === 'a' && d[0] === DATA && lose, { minRtoMs: 300 });
    s.a.send(bytes(10));
    flush();
    lose = true;
    const later = bytes(20, 7);
    s.a.send(later);
    flush();
    lose = false;
    vi.advanceTimersByTime(299);
    flush();
    expect(got.b).toHaveLength(1);
    vi.advanceTimersByTime(1);
    flush();
    expect(got.b).toEqual([bytes(10), later]);
  });

  it('sends again only the lost packets, as soon as later ones show the gap, with no timeout', () => {
    let dropped = 0;
    const sent: number[] = [];
    // The relay drops the 2nd and 3rd data packets once (its queue was full).
    const { s, got, flush } = pair(
      (d, from) => {
        if (from !== 'a' || d[0] !== DATA) return false;
        sent.push(seqOf(d));
        return [1, 2].includes(seqOf(d)) && dropped++ < 2;
      },
      { maxDatagram: 20 },
    );
    const m = bytes(80); // 8 packets
    s.a.send(m);
    flush();
    expect(got.b).toEqual([m]);
    expect(sent).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 1, 2]);
    expect(s.a.backlog).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('gets through when acknowledgements are lost too, backing off while it waits', () => {
    let acksLost = 3;
    const { s, got, flush, wire } = pair((d) => d[0] === ACK && acksLost-- > 0, {
      startRtoMs: 100,
      maxRtoMs: 400,
    });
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
    const { s, got, flush } = pair((_, from) => from === 'a' && down, { startRtoMs: 10_000 });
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

  it('keeps what follows a lost first packet, and hands it all on once that comes', () => {
    let lostFirst = false;
    const { s, got, flush } = pair(
      (d, from) => from === 'a' && d[0] === DATA && seqOf(d) === 0 && !lostFirst && (lostFirst = true),
      { maxDatagram: 20 },
    );
    const m = bytes(60); // 6 packets
    s.a.send(m);
    flush();
    // The 5 that came after it showed the gap: packet 0 went again at once.
    expect(got.b).toEqual([m]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('never goes back to a stream it left, even for a late first packet of it', () => {
    const { s, got } = pair();
    const old: Uint8Array[] = [];
    const first = new ReliableStream((d) => old.push(d), () => {});
    first.send(bytes(4, 1));
    s.b.receive(old[0]);
    const second = new ReliableStream((d) => s.b.receive(d), () => {});
    second.send(bytes(4, 2));
    s.b.receive(old[0]); // the old stream's first packet again, late
    second.send(bytes(4, 3));
    expect(got.b).toEqual([bytes(4, 1), bytes(4, 2), bytes(4, 3)]);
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

  it('stops its timers and sends nothing after close', () => {
    const sent: Uint8Array[] = [];
    const a = new ReliableStream((d) => sent.push(d), () => {}, { startRtoMs: 10 });
    a.send(bytes(10));
    a.close();
    vi.advanceTimersByTime(1000);
    a.send(bytes(10));
    expect(sent.length).toBe(1);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('waits while the socket is full and carries on once it drains', () => {
    let full = true;
    const { s, got, queue, flush } = pair(undefined, { canSend: () => !full });
    s.a.send(bytes(10));
    expect(queue.length).toBe(0);
    vi.advanceTimersByTime(50);
    expect(queue.length).toBe(0);
    full = false;
    vi.advanceTimersByTime(5);
    flush();
    expect(got.b).toEqual([bytes(10)]);
  });

  it('gives back what was not wholly acknowledged when taken apart', () => {
    let lose = false;
    const { s, flush } = pair((d, from) => from === 'b' && lose, { maxDatagram: 20 });
    const one = bytes(10, 1);
    s.a.send(one);
    flush();
    lose = true; // b's answers stop arriving
    const two = bytes(30, 2); // 3 packets, all delivered, the first one's answer lost
    const three = bytes(5, 3);
    s.a.send(two);
    s.a.send(three);
    flush();
    expect(s.a.takeUnacked()).toEqual([two, three]);
    expect(s.a.backlog).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
  });
});
