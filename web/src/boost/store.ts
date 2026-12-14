/**
 * Where a downloaded file's chunks wait until the person saves it. In IndexedDB when the browser
 * has it (Safari keeps stored blobs on disk, so a big file doesn't have to fit in memory; it works
 * on plain `http://` pages, unlike the private file system), else in memory.
 */

export interface ChunkStore {
  put(file: string, index: number, chunk: Uint8Array): Promise<void>;
  /** The whole file, chunks in order. */
  blob(file: string, chunks: number, type?: string): Promise<Blob>;
  /** Drops whatever an earlier visit left. */
  clear(): Promise<void>;
}

export function memoryStore(): ChunkStore {
  const held = new Map<string, Blob>();
  return {
    put: async (file, index, chunk) =>
      void held.set(`${file}/${index}`, new Blob([chunk as BlobPart])),
    async blob(file, chunks, type) {
      const parts = Array.from({ length: chunks }, (_, i) => held.get(`${file}/${i}`)!);
      for (let i = 0; i < chunks; i++) held.delete(`${file}/${i}`);
      return new Blob(parts, { type });
    },
    clear: async () => held.clear(),
  };
}

const DB = 'bloop-boost';
const STORE = 'chunks';

const done = <T>(req: IDBRequest<T>) =>
  new Promise<T>((resolve, reject) => {
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error('storage failed'));
  });

/** IndexedDB if it opens and keeps blobs, else memory. */
export async function openStore(): Promise<ChunkStore> {
  if (typeof indexedDB === 'undefined') return memoryStore();
  let db: IDBDatabase;
  try {
    const open = indexedDB.open(DB, 1);
    open.onupgradeneeded = () => open.result.createObjectStore(STORE);
    db = await done(open);
  } catch {
    return memoryStore();
  }
  const store = (mode: IDBTransactionMode) => db.transaction(STORE, mode).objectStore(STORE);
  // Some browsers open IndexedDB but can't keep blobs in it (WebKit in private or ephemeral
  // sessions): try one first.
  try {
    await done(store('readwrite').put(new Blob([new Uint8Array(1)]), 'probe'));
    await done(store('readwrite').delete('probe'));
  } catch {
    db.close();
    return memoryStore();
  }
  return {
    put: async (file, index, chunk) =>
      void (await done(store('readwrite').put(new Blob([chunk as BlobPart]), `${file}/${index}`))),
    async blob(file, chunks, type) {
      const parts: Blob[] = [];
      for (let i = 0; i < chunks; i++)
        parts.push(await done(store('readonly').get(`${file}/${i}`) as IDBRequest<Blob>));
      // The stored chunks stay until the next visit clears them: the blob is read from them
      // when the person saves it, which may be long after this.
      return new Blob(parts, { type });
    },
    clear: async () => void (await done(store('readwrite').clear())),
  };
}
