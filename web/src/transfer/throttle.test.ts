import { describe, expect, it } from 'vitest';
import { Throttle } from './throttle.ts';

/** A clock that only moves when something sleeps. */
function rig() {
  let t = 0;
  const slept: number[] = [];
  const th = new Throttle(
    () => t,
    async (ms) => {
      slept.push(ms);
      t += ms;
    },
  );
  return { th, now: () => t, slept, wait: (ms: number) => (t += ms) };
}

describe('Throttle', () => {
  it('holds a stream to the limit: 10 MB at 2 MB/s takes 5 seconds', async () => {
    const { th, now } = rig();
    const MB = 1024 * 1024;
    for (let i = 0; i < 10; i++) await th.take(MB, 2 * MB);
    // The last piece may leave once the nine before it have had their time.
    expect(Math.round(now())).toBe(4500);
  });
  it('does nothing without a limit', async () => {
    const { th, slept, now } = rig();
    for (let i = 0; i < 100; i++) await th.take(1 << 20, 0);
    expect(slept).toEqual([]);
    expect(now()).toBe(0);
  });
  it('does not save up a pause as a burst', async () => {
    const { th, slept, wait } = rig();
    await th.take(1000, 1000);
    wait(60_000);
    await th.take(1000, 1000);
    expect(slept).toEqual([]); // both went at once: the second came a minute later
    await th.take(1000, 1000);
    expect(slept).toEqual([1000]); // but the third must wait for the second's time
  });
  it('takes a limit that changes between pieces', async () => {
    const { th, slept } = rig();
    await th.take(1000, 1000);
    await th.take(1000, 1000); // waits 1000, then reserves 1000 more
    await th.take(1000, 10_000); // a faster limit: still waits for what was reserved
    expect(slept).toEqual([1000, 1000]);
  });
});
