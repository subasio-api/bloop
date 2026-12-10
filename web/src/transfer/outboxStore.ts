import { createStore, del, set, values } from 'idb-keyval';
import { storage } from '../lib/storage.ts';
import { blocks } from '../lib/transfer.ts';
import { COPY_PREFIX, Outbox, type ParcelDb, type ParcelFiles } from './outbox.ts';

let store: ReturnType<typeof createStore> | undefined;
// Its own database: the waiting list never mixes with contacts or the room's saved state.
const idb = () => (store ??= createStore('bloop-outbox', 'parcels'));

const db: ParcelDb = {
  all: () => values(idb()),
  put: (p) => set(p.id, p, idb()),
  del: (id) => del(id, idb()),
};

const files: ParcelFiles = {
  async keep(file) {
    const name = COPY_PREFIX + crypto.randomUUID();
    try {
      let at = 0;
      // An empty file has no blocks: the empty write below still creates it.
      for await (const b of blocks(file)) {
        await storage.write(name, at, b);
        at += b.length;
      }
      if (!at) await storage.write(name, 0, new Uint8Array(0));
    } catch (e) {
      await storage.remove(name).catch(() => {});
      throw e;
    }
    return name;
  },
  async open(copy, name, type) {
    if (!(await storage.names()).includes(copy)) return undefined;
    return new File([await storage.file(copy)], name, { type });
  },
  drop: (copy) => storage.remove(copy),
};

/** This device's waiting list. */
export const outbox = new Outbox(db, files);

let loaded: Promise<void> | undefined;
/** Reads the waiting list once; every use waits for this. */
export const loadOutbox = () => (loaded ??= outbox.load().catch((e) => console.warn('bloop: no waiting list', e)));
