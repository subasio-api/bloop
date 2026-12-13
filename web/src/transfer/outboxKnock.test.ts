import { describe, expect, it } from 'vitest';
import type { KnockSource } from '../transport/presenceStatus.ts';
import { knockForQueued } from './outboxKnock.ts';
import { device } from './outboxRig.ts';

const file = (name: string) => new File([new Uint8Array(10)], name);

describe('files queued for someone knock for them (H2)', () => {
  it('knocks from the oldest waiting file, and stops once nothing waits', async () => {
    const d = device();
    const early = await d.open(1_796_700_000_000);
    await early.queue('bea', file('a.txt'));
    const outbox = await d.open(1_796_700_090_000); // a reload, later: the first file is still the oldest
    const calls: [string, number | undefined, KnockSource][] = [];
    const stop = knockForQueued(outbox, (k, s, src) => calls.push([k, s, src]));
    expect(calls).toEqual([['bea', 1_796_700_000, 'queued']]);

    const second = await outbox.queue('cy', file('b.txt'));
    expect(calls.at(-1)).toEqual(['cy', 1_796_700_090, 'queued']);
    await outbox.remove(second.id);
    expect(calls.at(-1)).toEqual(['cy', undefined, 'queued']);
    await outbox.cancelFor('bea');
    expect(calls.at(-1)).toEqual(['bea', undefined, 'queued']);

    stop();
    const n = calls.length;
    await outbox.queue('dee', file('c.txt'));
    expect(calls.length).toBe(n);
  });

  it('only ever knocks for the people files wait for', async () => {
    const outbox = await device().open();
    const keys = new Set<string>();
    knockForQueued(outbox, (k) => keys.add(k));
    expect(keys.size).toBe(0);
    await outbox.queue('bea', file('a.txt'));
    await outbox.queue('bea', file('b.txt'));
    expect([...keys]).toEqual(['bea']);
  });
});
