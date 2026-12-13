import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { LANES, Lanes, STALL_MS, STRIPE_AT } from './lanes.ts';

/** Two ends with `n` lanes each, joined lane to lane; `cut` says a lane's datagrams are lost. */
function ends(n: number, cut: (lane: number) => boolean = () => false) {
  const got: Uint8Array[] = [];
  const perLane = Array<number>(n).fill(0);
  const wire = (to: () => Lanes, lane: number, count: boolean) => ({
    out: (d: Uint8Array) => {
      if (count) perLane[lane]++;
      if (cut(lane)) return;
      const copy = d.slice();
      setTimeout(() => to().receive(lane, copy), 1);
    },
    canSend: () => true,
  });
  const a: Lanes = new Lanes(Array.from({ length: n }, (_, i) => wire(() => b, i, true)), () => {}, {
    now: () => Date.now(),
  });
  const b: Lanes = new Lanes(Array.from({ length: n }, (_, i) => wire(() => a, i, false)), (f) => got.push(f), {
    now: () => Date.now(),
  });
  return { a, b, got, perLane };
}

const frame = (i: number, size = 200 * 1024) => {
  const f = new Uint8Array(size);
  new DataView(f.buffer).setUint32(0, i);
  return f;
};
const ids = (got: Uint8Array[]) => got.map((f) => new DataView(f.buffer, f.byteOffset).getUint32(0));

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('Lanes', () => {
  it('keeps small amounts on the first lane', async () => {
    const { a, got, perLane } = ends(LANES);
    a.probe();
    await vi.advanceTimersByTimeAsync(50);
    for (let i = 0; i < 3; i++) a.send(frame(i, 1000));
    await vi.advanceTimersByTimeAsync(50);
    expect(ids(got)).toEqual([0, 1, 2]);
    expect(perLane.slice(1)).toEqual([1, 1]); // just the probes
    a.close();
  });

  it('spreads a big transfer over the proven lanes and puts it back in order', async () => {
    const { a, got, perLane } = ends(LANES);
    a.probe();
    await vi.advanceTimersByTimeAsync(50);
    const count = Math.ceil((4 * STRIPE_AT) / (200 * 1024));
    for (let i = 0; i < count; i++) a.send(frame(i));
    await vi.advanceTimersByTimeAsync(2000);
    expect(ids(got)).toEqual(Array.from({ length: count }, (_, i) => i));
    for (const n of perLane) expect(n).toBeGreaterThan(5);
    a.close();
  });

  it('never uses a lane that has not answered', async () => {
    const { a, got, perLane } = ends(LANES, (lane) => lane === 2);
    a.probe();
    await vi.advanceTimersByTimeAsync(50);
    for (let i = 0; i < 30; i++) a.send(frame(i));
    await vi.advanceTimersByTimeAsync(2000);
    expect(ids(got)).toEqual(Array.from({ length: 30 }, (_, i) => i));
    expect(perLane[2]).toBeLessThan(10); // its probe, sent again now and then
    a.close();
  });

  it('moves the frames of a lane that stopped answering to the first lane', async () => {
    let dead = false;
    const { a, got } = ends(LANES, (lane) => dead && lane === 1);
    a.probe();
    await vi.advanceTimersByTimeAsync(50);
    dead = true;
    for (let i = 0; i < 30; i++) a.send(frame(i));
    await vi.advanceTimersByTimeAsync(STALL_MS + 3000);
    expect(ids(got)).toEqual(Array.from({ length: 30 }, (_, i) => i));
    expect(a.backlog).toBe(0);
    a.close();
  });

  it('with one lane (an older device) sends frames as they are, with no index', async () => {
    const seen: Uint8Array[] = [];
    const got: Uint8Array[] = [];
    const a: Lanes = new Lanes(
      [{ out: (d) => (seen.push(d), setTimeout(() => b.receive(0, d.slice()))), canSend: () => true }],
      () => {},
    );
    const b: Lanes = new Lanes([{ out: (d) => setTimeout(() => a.receive(0, d.slice())), canSend: () => true }], (f) => got.push(f));
    const f = Uint8Array.of(9, 8, 7);
    a.send(f);
    await vi.advanceTimersByTimeAsync(10);
    expect(got).toEqual([f]);
    expect([...seen[0].subarray(10)]).toEqual([9, 8, 7]); // right after the 10-byte packet head
    a.close();
    b.close();
  });

  it('gives back unacknowledged frames from every lane in the order they were sent', async () => {
    const { a } = ends(LANES, () => true);
    for (let i = 0; i < 20; i++) a.send(frame(i));
    expect(ids(a.takeUnacked())).toEqual(Array.from({ length: 20 }, (_, i) => i));
  });
});
