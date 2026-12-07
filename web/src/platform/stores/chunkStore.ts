/** A file kept as a list of pieces, for browsers without OPFS sync access handles. */
import type { Backend, StoreKind } from './backend.ts';

/** The pieces themselves: in the browser's database, or in memory. */
export interface ChunkDb {
  put(name: string, offset: number, part: Blob): Promise<void>;
  /** In offset order. */
  parts(name: string): Promise<Blob[]>;
  remove(name: string): Promise<void>;
  names(): Promise<string[]>;
}

/** Small writes are gathered into pieces of about this size. */
export const PART_BYTES = 4 * 1024 * 1024;

interface Open {
  /** Bytes already in the database. */
  saved: number;
  /** Bytes still gathering. */
  pending: Uint8Array<ArrayBuffer>[];
  buffered: number;
}

export function chunkStore(kind: StoreKind, db: ChunkDb): Backend {
  const open = new Map<string, Promise<Open>>();

  function state(name: string): Promise<Open> {
    let s = open.get(name);
    if (!s) {
      s = db.parts(name).then((parts) => ({
        saved: parts.reduce((n, p) => n + p.size, 0),
        pending: [],
        buffered: 0,
      }));
      open.set(name, s);
    }
    return s;
  }

  async function flush(name: string, s: Open) {
    if (!s.buffered) return;
    await db.put(name, s.saved, new Blob(s.pending));
    s.saved += s.buffered;
    s.pending = [];
    s.buffered = 0;
  }

  return {
    kind,
    async size(name) {
      const s = await state(name);
      return s.saved + s.buffered;
    },
    async write(name, offset, bytes) {
      const s = await state(name);
      if (offset !== s.saved + s.buffered) throw new Error('write out of order');
      s.pending.push(new Uint8Array(bytes));
      s.buffered += bytes.length;
      if (s.buffered >= PART_BYTES) await flush(name, s);
    },
    async file(name) {
      await flush(name, await state(name));
      return new Blob(await db.parts(name));
    },
    async remove(name) {
      open.delete(name);
      await db.remove(name);
    },
    // Includes files whose first piece is still gathering.
    names: async () => [...new Set([...(await db.names()), ...open.keys()])],
  };
}
