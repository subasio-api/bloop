import { describe, expect, it } from 'vitest';
import { AT_ONCE, SMALL_AT_ONCE, SMALL_BYTES, SendQueue } from './sendQueue.ts';

const BIG = 10 * SMALL_BYTES;
const job = (id: string, size = BIG) => ({ offer: { id, size } });
const filled = (n: number) => {
  const q = new SendQueue<ReturnType<typeof job>>();
  for (let i = 0; i < n; i++) q.add('them', job(`f${i}`));
  return q;
};

describe('SendQueue', () => {
  it('"Send this first" moves files to the front, in order, and the next free place goes to them', () => {
    const q = filled(AT_ONCE + 3);
    const link = { closed: false };
    const going = Array.from({ length: AT_ONCE }, () => q.take('them', link)!);
    q.first('them', new Set([`f${AT_ONCE + 2}`, `f${AT_ONCE + 1}`]));
    // Files on their way keep going (the first one's progress is still the one shown); the moved
    // ones are next, in the order they were in.
    expect(q.head('them')?.offer.id).toBe('f0');
    expect(q.take('them', link)).toBeUndefined();
    q.finish('them', going[0]);
    const next = q.take('them', link);
    expect(next?.job.offer.id).toBe(`f${AT_ONCE + 1}`);
    q.first('nobody', new Set(['f0']));
    expect(q.keys()).toEqual(['them']);
  });

  it('lets small files go many at once', () => {
    const q = new SendQueue<ReturnType<typeof job>>();
    const link = { closed: false };
    for (let i = 0; i < SMALL_AT_ONCE + 2; i++) q.add('them', job(`s${i}`, 100 * 1024));
    for (let i = 0; i < SMALL_AT_ONCE; i++) expect(q.take('them', link)).toBeDefined();
    expect(q.take('them', link)).toBeUndefined();
  });

  it('keeps a big file to the usual few, and a big one going holds small ones back', () => {
    const link = { closed: false };
    const q = new SendQueue<ReturnType<typeof job>>();
    for (let i = 0; i < AT_ONCE; i++) q.add('them', job(`s${i}`, 100));
    q.add('them', job('big'));
    for (let i = 0; i < AT_ONCE; i++) q.take('them', link);
    expect(q.take('them', link)).toBeUndefined();
    const r = new SendQueue<ReturnType<typeof job>>();
    r.add('them', job('big'));
    for (let i = 0; i < AT_ONCE + 2; i++) r.add('them', job(`s${i}`, 100));
    for (let i = 0; i < AT_ONCE; i++) r.take('them', link);
    expect(r.take('them', link)).toBeUndefined();
  });

  it('starts a few files at once, oldest first, and the next when one is finished', () => {
    const q = filled(AT_ONCE + 2);
    const link = { closed: false };
    const taken = Array.from({ length: AT_ONCE }, () => q.take('them', link)!);
    expect(taken.map((e) => e.job.offer.id)).toEqual(['f0', 'f1', 'f2', 'f3']);
    expect(q.take('them', link)).toBeUndefined();
    q.finish('them', taken[2]);
    expect(q.take('them', link)!.job.offer.id).toBe('f4');
    expect(q.head('them')!.offer.id).toBe('f0');
  });

  it('gives a file again after its attempt stopped or its connection closed', () => {
    const q = filled(1);
    const old = { closed: false };
    const first = q.take('them', old)!;
    q.release(first, old);
    expect(q.take('them', old)).toBe(first);
    old.closed = true;
    const fresh = { closed: false };
    expect(q.take('them', fresh)).toBe(first);
    // The old attempt winding down late must not free the file the new one is sending.
    q.release(first, old);
    expect(q.take('them', fresh)).toBeUndefined();
  });

  it('never sends the same file twice at once', () => {
    const q = new SendQueue<ReturnType<typeof job>>();
    const same = job('again');
    q.add('them', same);
    q.add('them', same);
    const link = { closed: false };
    const first = q.take('them', link)!;
    expect(q.take('them', link)).toBeUndefined();
    q.finish('them', first);
    expect(q.take('them', link)).toBeDefined();
  });

  it('shows the progress of the oldest unfinished file', () => {
    const q = new SendQueue<ReturnType<typeof job>>();
    q.add('them', job('f0', 100));
    q.add('them', job('f1', 100));
    const link = { closed: false };
    const a = q.take('them', link)!;
    q.take('them', link);
    q.progress('them', 'f1', 50);
    expect(q.fraction('them')).toBeUndefined();
    q.progress('them', 'f0', 25);
    expect(q.fraction('them')).toBe(0.25);
    q.finish('them', a);
    expect(q.fraction('them')).toBe(0.5);
  });

  it('forgets a device once nothing is left for it', () => {
    const q = filled(1);
    expect(q.keys()).toEqual(['them']);
    q.finish('them', q.take('them', { closed: false })!);
    expect(q.keys()).toEqual([]);
    expect(q.head('them')).toBeUndefined();
  });
});
