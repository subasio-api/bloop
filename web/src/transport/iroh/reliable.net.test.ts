// ReliableStream over a simulated relay that loses, reorders and repeats datagrams, with latency.
// Every message must come out once, whole and in order, without the sender stalling on timeouts.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DATA, ReliableStream } from './reliable.ts';

/** Deterministic randomness, so a failure can be run again. */
function rng(seed: number) {
  let x = seed >>> 0 || 1;
  return () => {
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    return (x >>> 0) / 2 ** 32;
  };
}

interface Net {
  loss: number;
  /** Chance a datagram is held back behind later ones. */
  reorder: number;
  duplicate: number;
  latencyMs: number;
}

function run(net: Net, count: number, size: number, seed = 7) {
  const r = rng(seed);
  const got: Uint8Array[] = [];
  const sent = { data: 0, unique: new Set<number>() };
  const deliver = (to: () => ReliableStream, d: Uint8Array) => {
    if (r() < net.loss) return;
    const later = r() < net.reorder ? net.latencyMs * (1 + r()) : 0;
    setTimeout(() => to().receive(d), net.latencyMs + later);
    if (r() < net.duplicate) setTimeout(() => to().receive(d.slice()), net.latencyMs + 1);
  };
  const a: ReliableStream = new ReliableStream(
    (d) => {
      if (d[0] === DATA) {
        sent.data++;
        sent.unique.add(new DataView(d.buffer, d.byteOffset).getUint32(5));
      }
      deliver(() => b, d.slice());
    },
    () => {},
    { maxDatagram: 1024 + 10, now: () => Date.now() },
  );
  const b: ReliableStream = new ReliableStream((d) => deliver(() => a, d.slice()), (m) => got.push(m), {
    now: () => Date.now(),
  });
  const msgs = Array.from({ length: count }, (_, i) => Uint8Array.from({ length: size }, (_, j) => (i * 7 + j) & 0xff));
  for (const m of msgs) a.send(m);
  const start = Date.now();
  for (let t = 0; t < 600_000 && a.backlog > 0; t += 10) vi.advanceTimersByTime(10);
  vi.advanceTimersByTime(net.latencyMs * 4);
  const ms = Date.now() - start;
  a.close();
  b.close();
  return { got, msgs, ms, sent };
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('ReliableStream on a bad relay', () => {
  it('delivers every message once and in order through loss, reordering and repeats', () => {
    const { got, msgs } = run({ loss: 0.05, reorder: 0.1, duplicate: 0.05, latencyMs: 30 }, 300, 3000);
    expect(got.length).toBe(msgs.length);
    expect(got).toEqual(msgs);
  });

  it('sends again little more than what was lost, and keeps moving (no timeout per loss)', () => {
    const packets = 2000;
    const { got, ms, sent } = run({ loss: 0.05, reorder: 0, duplicate: 0, latencyMs: 40 }, packets, 1024);
    expect(got.length).toBe(packets);
    expect(sent.unique.size).toBe(packets);
    // About 5% lost, plus losses of repeats and the odd spurious repeat.
    expect(sent.data).toBeLessThan(packets * 1.2);
    // About 100 losses at 80 ms per round trip. The old go-back-N waited 1.5 s (and more) per loss
    // and sent the whole window again: over 150 s here.
    expect(ms).toBeLessThan(30_000);
  });

  it('opens its window quickly when nothing is lost', () => {
    const packets = 4000;
    const { got, ms, sent } = run({ loss: 0, reorder: 0, duplicate: 0, latencyMs: 40 }, packets, 1024);
    expect(got.length).toBe(packets);
    expect(sent.data).toBe(packets);
    // Slow start (16, 32, ... 256 packets per 80 ms round trip), then 256 a round trip: about 1.5 s.
    // The old fixed window of 64 needed 5 s.
    expect(ms).toBeLessThan(2_000);
  });

  it('gets through a burst where everything is lost for two seconds', () => {
    const r = rng(3);
    let blackout = false;
    const got: Uint8Array[] = [];
    const a: ReliableStream = new ReliableStream(
      (d) => !blackout && r() > 0.01 && setTimeout(() => b.receive(d.slice()), 20),
      () => {},
      { now: () => Date.now() },
    );
    const b: ReliableStream = new ReliableStream(
      (d) => !blackout && setTimeout(() => a.receive(d.slice()), 20),
      (m) => got.push(m),
      { now: () => Date.now() },
    );
    for (let i = 0; i < 50; i++) a.send(Uint8Array.of(i));
    vi.advanceTimersByTime(10);
    blackout = true;
    for (let i = 50; i < 100; i++) a.send(Uint8Array.of(i));
    vi.advanceTimersByTime(2000);
    blackout = false;
    vi.advanceTimersByTime(30_000);
    expect(got.map((m) => m[0])).toEqual(Array.from({ length: 100 }, (_, i) => i));
    a.close();
    b.close();
  });
});
