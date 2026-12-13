import { beforeEach, describe, expect, it, vi } from 'vitest';

const disk = vi.hoisted(() => new Map<string, unknown>());
vi.mock('idb-keyval', () => ({
  get: async (k: string) => disk.get(k),
  set: async (k: string, v: unknown) => void disk.set(k, v),
}));

import { useBloop } from '../store.ts';
import { useSent } from '../transfer/sentLog.ts';
import { addEntry, clearTransferHistory, startHistory, useHistory, type HistoryEntry } from './transferHistory.ts';

const entry = (n: number): HistoryEntry => ({ id: `e${n}`, dir: 'in', name: `f${n}`, size: n, who: 'Bea', at: n });
const flush = () => new Promise((r) => setTimeout(r, 0));

describe('addEntry', () => {
  it('puts the newest first and keeps at most the limit', () => {
    let l: HistoryEntry[] = [];
    for (let i = 1; i <= 5; i++) l = addEntry(l, entry(i), 3);
    expect(l.map((e) => e.id)).toEqual(['e5', 'e4', 'e3']);
  });
  it('ignores an entry it already has', () => {
    const l = addEntry([], entry(1));
    expect(addEntry(l, entry(1))).toBe(l);
  });
});

describe('the kept history', () => {
  beforeEach(() => {
    useBloop.setState({ inbox: [], keepHistory: true, known: {}, renames: {}, groups: [] });
    useSent.setState({ items: [] });
  });

  it('records a file when it finishes arriving or being delivered, and keeps it across a restart', async () => {
    await startHistory();
    const file = { name: 'a.pdf', size: 10, mime: '', store: 's', received: 0, status: 'receiving' as const };
    useBloop.setState({ inbox: [{ id: 'i1', from: 'k1', at: 1, file }] });
    await flush();
    expect(useHistory.getState().items).toEqual([]); // still arriving: not yet
    useBloop.setState({ inbox: [{ id: 'i1', from: 'k1', at: 1, file: { ...file, status: 'done' } }] });
    await flush();
    expect(useHistory.getState().items.map((e) => [e.dir, e.name, e.size])).toEqual([['in', 'a.pdf', 10]]);

    const f = new File(['x'], 'b.txt');
    useSent.setState({ items: [{ id: 's1', name: 'b.txt', size: 1, at: 1, file: f, to: { k2: 'sending' } }] });
    useSent.setState({ items: [{ id: 's1', name: 'b.txt', size: 1, at: 1, file: f, to: { k2: 'done' } }] });
    useSent.setState({ items: [{ id: 's1', name: 'b.txt', size: 1, at: 1, file: f, to: { k2: 'saved' } }] }); // not twice
    await flush();
    expect(useHistory.getState().items.map((e) => [e.dir, e.name])).toEqual([
      ['out', 'b.txt'],
      ['in', 'a.pdf'],
    ]);
    expect((disk.get('transferHistory') as HistoryEntry[]).length).toBe(2);
  });

  it('a declined or failed file is not history, and nothing is added while it is off', async () => {
    await startHistory();
    const f = new File(['x'], 'c.txt');
    useSent.setState({ items: [{ id: 's2', name: 'c.txt', size: 1, at: 1, file: f, to: { k2: 'declined', k3: 'failed' } }] });
    useBloop.setState({ keepHistory: false });
    useSent.setState({ items: [{ id: 's3', name: 'd.txt', size: 1, at: 1, file: f, to: { k2: 'done' } }] });
    await flush();
    expect(useHistory.getState().items.some((e) => e.name === 'c.txt' || e.name === 'd.txt')).toBe(false);
  });

  it('clearing removes it here and on disk', async () => {
    useHistory.setState({ items: [entry(1), entry(2)] });
    await clearTransferHistory();
    expect(useHistory.getState().items).toEqual([]);
    expect(disk.get('transferHistory')).toEqual([]);
  });
});
