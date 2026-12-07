import { createStore, delMany, getMany, keys, set } from 'idb-keyval';
import type { ChunkDb } from './chunkStore.ts';

/** Keys are [file name, offset]. */
type Key = [string, number];

export function idbChunks(): ChunkDb {
  const store = createStore('bloop-files', 'parts');
  const all = () => keys<Key>(store);
  const of = async (name: string) =>
    (await all()).filter((k) => k[0] === name).sort((a, b) => a[1] - b[1]);
  return {
    async put(name, offset, part) {
      try {
        await set([name, offset], part, store);
      } catch (e) {
        if ((e as Error | null)?.name === 'QuotaExceededError') throw e;
        // Some WebKit sessions (private windows) refuse Blobs but take the raw bytes.
        await set([name, offset], await part.arrayBuffer(), store);
      }
    },
    parts: async (name) =>
      (await getMany<Blob | ArrayBuffer>(await of(name), store)).map((p) =>
        p instanceof Blob ? p : new Blob([p!]),
      ),
    remove: async (name) => delMany(await of(name), store),
    names: async () => [...new Set((await all()).map((k) => k[0]))],
  };
}

/** The most held in memory when a browser offers no storage at all. */
export const MEMORY_LIMIT = 256 * 1024 * 1024;

export function memoryChunks(limit = MEMORY_LIMIT): ChunkDb {
  const files = new Map<string, Map<number, Blob>>();
  let held = 0;
  return {
    async put(name, offset, part) {
      if (held + part.size > limit)
        throw new DOMException(
          'No space available: this browser only lets bloop use memory',
          'QuotaExceededError',
        );
      held += part.size;
      const parts = files.get(name) ?? new Map<number, Blob>();
      files.set(name, parts.set(offset, part));
    },
    parts: async (name) =>
      [...(files.get(name) ?? [])].sort((a, b) => a[0] - b[0]).map(([, p]) => p),
    async remove(name) {
      for (const p of files.get(name)?.values() ?? []) held -= p.size;
      files.delete(name);
    },
    names: async () => [...files.keys()],
  };
}
