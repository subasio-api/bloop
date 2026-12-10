import { describe, expect, it } from 'vitest';
import { COPY_PREFIX, Outbox, type Parcel, type ParcelDb, type ParcelFiles } from './outbox.ts';

/** The device: what survives a reload (the db and the copies), kept apart from the Outbox in memory. */
function device() {
  const rows = new Map<string, Parcel>();
  const copies = new Map<string, Blob>();
  let n = 0;
  const db: ParcelDb = {
    all: async () => [...rows.values()].map((p) => structuredClone(p)),
    put: async (p) => void rows.set(p.id, structuredClone(p)),
    del: async (id) => void rows.delete(id),
  };
  const files: ParcelFiles = {
    keep: async (f) => {
      const name = COPY_PREFIX + n++;
      copies.set(name, new Blob([await f.arrayBuffer()]));
      return name;
    },
    open: async (c, name, type) => (copies.has(c) ? new File([copies.get(c)!], name, { type }) : undefined),
    drop: async (c) => void copies.delete(c),
  };
  let ids = 0;
  const open = async (now = 1) => {
    const o = new Outbox(db, files, () => `p${ids++}`, () => now);
    await o.load();
    return o;
  };
  return { rows, copies, open };
}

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
