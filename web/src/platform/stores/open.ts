import { pickBackend, type Backend } from './backend.ts';
import { chunkStore, type ChunkDb } from './chunkStore.ts';
import { idbChunks, memoryChunks } from './chunkDbs.ts';
import { opfsStore } from './opfs.ts';

/** The browser database, if it really accepts file pieces. */
async function idbStore(db: ChunkDb = idbChunks()): Promise<Backend> {
  const probe = `probe-${crypto.randomUUID()}`;
  try {
    await db.put(probe, 0, new Blob([new Uint8Array(1)]));
    if ((await db.parts(probe))[0]?.size !== 1) throw new Error('the database lost the bytes');
  } finally {
    await db.remove(probe).catch(() => {});
  }
  return chunkStore('idb', db);
}

/** Disk first, then the database, then memory (small files only). */
export const openBackend = () =>
  pickBackend([opfsStore, () => idbStore(), async () => chunkStore('memory', memoryChunks())]);
