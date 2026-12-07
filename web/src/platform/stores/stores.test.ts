import { describe, expect, it } from 'vitest';
import { pickBackend, type Backend } from './backend.ts';
import { PART_BYTES, chunkStore } from './chunkStore.ts';
import { memoryChunks } from './chunkDbs.ts';
import { Incoming, type FileOffer } from '../../lib/transfer.ts';

const bytes = (n: number, from = 0) => Uint8Array.from({ length: n }, (_, i) => (from + i) % 251);
const read = async (b: Blob) => new Uint8Array(await b.arrayBuffer());

describe('a file kept in pieces (no OPFS sync handles)', () => {
  it('reads back what was written, in order, across several pieces', async () => {
    const store = chunkStore('idb', memoryChunks());
    const step = PART_BYTES / 2 + 7;
    for (let i = 0; i < 5; i++) await store.write('a', i * step, bytes(step, i * step));
    expect(await store.size('a')).toBe(5 * step);
    expect(await read(await store.file('a'))).toEqual(bytes(5 * step));
  });

  it('keeps its own copy, since the caller may reuse the buffer', async () => {
    const store = chunkStore('idb', memoryChunks());
    const buf = bytes(10);
    await store.write('a', 0, buf);
    buf.fill(0);
    expect(await read(await store.file('a'))).toEqual(bytes(10));
  });

  it('resumes after a reload from the last piece saved', async () => {
    const db = memoryChunks();
    const before = chunkStore('idb', db);
    await before.write('a', 0, bytes(PART_BYTES));
    await before.write('a', PART_BYTES, bytes(100, PART_BYTES)); // still gathering: lost on reload
    const after = chunkStore('idb', db);
    expect(await after.size('a')).toBe(PART_BYTES);
    await after.write('a', PART_BYTES, bytes(100, PART_BYTES));
    expect(await read(await after.file('a'))).toEqual(bytes(PART_BYTES + 100));
  });

  it('refuses a write out of order', async () => {
    const store = chunkStore('idb', memoryChunks());
    await expect(store.write('a', 5, bytes(1))).rejects.toThrow('out of order');
  });

  it('lists and removes files', async () => {
    const store = chunkStore('idb', memoryChunks());
    await store.write('a', 0, bytes(1));
    await store.write('b', 0, bytes(1));
    await store.file('a');
    expect((await store.names()).sort()).toEqual(['a', 'b']);
    await store.remove('a');
    expect(await store.names()).toEqual(['b']);
    expect(await store.size('a')).toBe(0);
  });

  it('receives a whole file the way a transfer does', async () => {
    const store = chunkStore('memory', memoryChunks());
    const offer: FileOffer = { t: 'file', id: 'x', name: 'x', size: 20, mime: '', hash: 'h' };
    const incoming = new Incoming(
      offer,
      {
        size: store.size,
        write: store.write,
        remove: store.remove,
        hash: async (name) => ((await store.file(name)).size === 20 ? 'h' : ''),
      },
      's',
    );
    expect(await incoming.start()).toBe(0);
    expect(await incoming.push(bytes(12))).toBe('more');
    expect(await incoming.push(bytes(8, 12))).toBe('done');
  });
});

describe('memory only, when the browser offers no storage', () => {
  it('says the device is out of space past its limit, and frees what is removed', async () => {
    const db = memoryChunks(10);
    await db.put('a', 0, new Blob([bytes(8)]));
    await expect(db.put('b', 0, new Blob([bytes(8)]))).rejects.toMatchObject({
      name: 'QuotaExceededError',
    });
    await db.remove('a');
    await db.put('b', 0, new Blob([bytes(8)]));
  });
});

describe('choosing a store', () => {
  const store = (kind: Backend['kind']) => async () => chunkStore(kind, memoryChunks());
  const broken = async (): Promise<Backend> => {
    throw new Error('not here');
  };

  it('takes the first one that works', async () => {
    expect((await pickBackend([store('opfs'), store('idb')])).kind).toBe('opfs');
    expect((await pickBackend([broken, store('idb'), store('memory')])).kind).toBe('idb');
    expect((await pickBackend([broken, broken, store('memory')])).kind).toBe('memory');
  });
});
