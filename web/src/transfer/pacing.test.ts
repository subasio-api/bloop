import { afterEach, describe, expect, it, vi } from 'vitest';

const metered = vi.hoisted(() => ({ on: false }));
vi.mock('../platform/metered.ts', () => ({ isMetered: () => metered.on, onMeteredChange: () => () => {} }));

import { useBloop } from '../store.ts';
import { pace, sendAnyway, usePacing } from './pacing.ts';

afterEach(() => {
  metered.on = false;
  useBloop.setState({ pauseMetered: true, capMBps: 0 });
  usePacing.setState({ holding: false, sendAnyway: false });
  vi.useRealTimers();
});

describe('pace', () => {
  it('goes straight through with no cap and no metered connection', async () => {
    await pace(1 << 20, () => false);
    expect(usePacing.getState().holding).toBe(false);
  });

  it('holds on a metered connection until it is not, or the person says send anyway', async () => {
    vi.useFakeTimers();
    metered.on = true;
    let done = false;
    const p = pace(10, () => false).then(() => (done = true));
    await vi.advanceTimersByTimeAsync(1000);
    expect(done).toBe(false);
    expect(usePacing.getState().holding).toBe(true);
    sendAnyway();
    await vi.advanceTimersByTimeAsync(300);
    await p;
    expect(done).toBe(true);
    expect(usePacing.getState().holding).toBe(false);
  });

  it('does not hold when the setting is off', async () => {
    metered.on = true;
    useBloop.setState({ pauseMetered: false });
    await pace(10, () => false);
    expect(usePacing.getState().holding).toBe(false);
  });

  it('stops waiting when the transfer ends', async () => {
    vi.useFakeTimers();
    metered.on = true;
    let stop = false;
    const p = pace(10, () => stop);
    await vi.advanceTimersByTimeAsync(500);
    stop = true;
    await vi.advanceTimersByTimeAsync(300);
    await p;
    expect(usePacing.getState().holding).toBe(false);
  });

  it('spaces pieces out under the cap', async () => {
    vi.useFakeTimers();
    useBloop.setState({ capMBps: 1 });
    const MIB = 1 << 20;
    const t0 = performance.now();
    const all = (async () => {
      for (let i = 0; i < 3; i++) await pace(MIB, () => false);
    })();
    await vi.advanceTimersByTimeAsync(2500);
    await all;
    // Three pieces of 1 MiB at 1 MiB/s: the third leaves two seconds in.
    expect(performance.now() - t0).toBeGreaterThanOrEqual(2000);
  });
});
