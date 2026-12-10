import { describe, expect, it } from 'vitest';
import { Flusher } from './outboxFlush.ts';
import { Outbox, type ParcelDb, type ParcelFiles } from './outbox.ts';
import { device } from './outboxRig.ts';

const file = (name: string, text = 'hello') => new File([text], name, { type: 'text/plain' });

describe('Outbox', () => {
  it('keeps a copy of a browser file and lists it for its person, oldest first', async () => {
    const d = device();
    const o = await d.open();
    await o.queue('ann', file('a.txt'));
    await o.queue('bob', file('b.txt'));
    await o.queue('ann', file('c.txt'));
    expect(o.for('ann').map((p) => p.name)).toEqual(['a.txt', 'c.txt']);
    expect(o.people().sort()).toEqual(['ann', 'bob']);
    expect(d.copies.size).toBe(3);
  });

  it('survives a reload: the same parcels come back and the copy still reads', async () => {
    const d = device();
    const before = await d.open();
    await before.queue('ann', file('a.txt', 'abc'));
    const after = await d.open();
    const [p] = after.for('ann');
    expect(p.name).toBe('a.txt');
    expect(p.size).toBe(3);
    const f = (await after.file(p)) as File;
    expect(await f.text()).toBe('abc');
  });

  it('keeps only the path in the app, with no copy', async () => {
    const d = device();
    const o = await d.open();
    const p = await o.queue('ann', { path: 'C:/x/big.iso', name: 'big.iso', size: 9e9, type: '' });
    expect(d.copies.size).toBe(0);
    expect(p.kept).toEqual({ path: 'C:/x/big.iso' });
    const again = await d.open();
    expect(await again.file(again.for('ann')[0])).toEqual({ path: 'C:/x/big.iso', name: 'big.iso', size: 9e9, type: '' });
  });

  it('cancel removes the parcel and deletes its copy, also after a reload', async () => {
    const d = device();
    const o = await d.open();
    const a = await o.queue('ann', file('a.txt'));
    await o.queue('ann', file('b.txt'));
    await o.remove(a.id);
    expect(o.for('ann').map((p) => p.name)).toEqual(['b.txt']);
    expect(d.copies.size).toBe(1);
    const after = await d.open();
    await after.cancelFor('ann');
    expect(after.people()).toEqual([]);
    expect(d.rows.size).toBe(0);
    expect(d.copies.size).toBe(0);
  });

  it('drops a parcel whose copy the browser lost, without blocking the rest', async () => {
    const d = device();
    const o = await d.open();
    const lost = await o.queue('ann', file('a.txt'));
    await o.queue('ann', file('b.txt'));
    d.copies.delete((lost.kept as { copy: string }).copy);
    expect(await o.file(lost)).toBeUndefined();
    expect(o.for('ann').map((p) => p.name)).toEqual(['b.txt']);
    expect(d.rows.has(lost.id)).toBe(false);
  });

  it('removes the copy again if the list could not be saved', async () => {
    const d = device();
    const db: ParcelDb = { all: async () => [], put: async () => Promise.reject(new Error('full')), del: async () => {} };
    const files: ParcelFiles = {
      keep: async () => (d.copies.set('out-x', new Blob()), 'out-x'),
      open: async () => undefined,
      drop: async (c) => void d.copies.delete(c),
    };
    const o = new Outbox(db, files);
    await expect(o.queue('ann', file('a.txt'))).rejects.toThrow('full');
    expect(d.copies.size).toBe(0);
    expect(o.for('ann')).toEqual([]);
  });

  it('hands waiting files over once a person is here, and removes each when settled', async () => {
    const d = device();
    const o = await d.open();
    await o.queue('ann', file('a.txt', 'one'));
    await o.queue('ann', file('b.txt', 'two'));
    await o.queue('bob', file('c.txt'));
    const sent: { name: string; key: string; settle: () => void }[] = [];
    const flusher = new Flusher(o, (f, key, settle) => sent.push({ name: f.name, key, settle }));
    await flusher.flush('ann');
    expect(sent.map((s) => s.name)).toEqual(['a.txt', 'b.txt']);
    // Coming back while they are still with the sender: nothing goes twice.
    await flusher.flush('ann');
    expect(sent).toHaveLength(2);
    sent[0].settle();
    await new Promise((r) => setTimeout(r));
    expect(o.for('ann').map((p) => p.name)).toEqual(['b.txt']);
    expect(d.copies.size).toBe(2);
    // A reload before the second settled: it is still waiting, and goes again.
    const after = await d.open();
    const again: string[] = [];
    await new Flusher(after, (f) => again.push(f.name)).flush('ann');
    expect(again).toEqual(['b.txt']);
  });

  it('sends nothing to a device whose key changed', async () => {
    const o = await device().open();
    await o.queue('ann', file('a.txt'));
    const sent: string[] = [];
    await new Flusher(o, (f) => sent.push(f.name), (k) => k === 'ann').flush('ann');
    expect(sent).toEqual([]);
    expect(o.for('ann')).toHaveLength(1);
  });

  it('tells listeners when the list changes', async () => {
    const o = await device().open();
    let n = 0;
    const off = o.onChange(() => n++);
    const p = await o.queue('ann', file('a.txt'));
    await o.remove(p.id);
    off();
    await o.queue('ann', file('b.txt'));
    expect(n).toBe(2);
  });
});
