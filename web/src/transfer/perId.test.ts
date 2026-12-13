import { describe, expect, it, vi } from 'vitest';
import { PerId } from './perId.ts';

const later = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

describe('PerId', () => {
  it('keeps one id in order, lets others go side by side, and settles when all of an id is over', async () => {
    const q = new PerId();
    const log: string[] = [];
    q.start('a', async () => (await later(20), log.push('a1')), vi.fn());
    q.start('a', async () => void log.push('a2'), vi.fn());
    q.start('b', async () => void log.push('b1'), vi.fn());
    await q.settled('b');
    expect(log).toEqual(['b1']);
    await q.settled('a');
    expect(log).toEqual(['b1', 'a1', 'a2']);
    await q.settled('never-seen');
  });

  it('reports a failure and carries on with the next job', async () => {
    const q = new PerId();
    const failed = vi.fn();
    const ran = vi.fn();
    q.start('a', async () => Promise.reject(new Error('no')), failed);
    q.start('a', async () => void ran(), failed);
    await q.settled('a');
    expect(failed).toHaveBeenCalledOnce();
    expect(ran).toHaveBeenCalledOnce();
  });
});
