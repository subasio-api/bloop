import { COPY_PREFIX, Outbox, type Parcel, type ParcelDb, type ParcelFiles } from './outbox.ts';

/**
 * A fake device for tests: what survives a reload (the saved list and the copies) is kept apart from the
 * `Outbox` in memory, so `open()` again is a reload.
 */
export function device() {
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
