import { createStore, del, set, values } from 'idb-keyval';
import { COPY_PREFIX, Outbox, type ParcelDb, type ParcelFiles } from './outbox.ts';

let store: ReturnType<typeof createStore> | undefined;
// Its own database: the waiting list never mixes with contacts or the room's saved state.
const idb = () => (store ??= createStore('bloop-outbox', 'parcels'));

const db: ParcelDb = {
  all: () => values(idb()),
  put: (p) => set(p.id, p, idb()),
  del: (id) => del(id, idb()),
};

// The storage worker starts only when a copy is first kept or read: the list is read at startup (its
// knocks), and that must not start a worker for someone with nothing waiting.
const storage = () => import('../lib/storage.ts').then((m) => m.storage);

const files: ParcelFiles = {
  async keep(file) {
    const [st, { blocks }] = await Promise.all([storage(), import('../lib/transfer.ts')]);
    const name = COPY_PREFIX + crypto.randomUUID();
    try {
      let at = 0;
      // An empty file has no blocks: the empty write below still creates it.
      for await (const b of blocks(file)) {
        await st.write(name, at, b);
        at += b.length;
      }
      if (!at) await st.write(name, 0, new Uint8Array(0));
    } catch (e) {
      await st.remove(name).catch(() => {});
      throw e;
    }
    return name;
  },
  async open(copy, name, type) {
    const st = await storage();
    if (!(await st.names()).includes(copy)) return undefined;
    return new File([await st.file(copy)], name, { type });
  },
  drop: async (copy) => (await storage()).remove(copy),
};

/** This device's waiting list. */
export const outbox = new Outbox(db, files);

let loaded: Promise<void> | undefined;
/** Reads the waiting list once; every use waits for this. */
export const loadOutbox = () => (loaded ??= outbox.load().catch((e) => console.warn('bloop: no waiting list', e)));

/** At startup: read the waiting list, and knock for everyone with files waiting for them. */
export async function startOutboxKnocks(): Promise<void> {
  const [{ knockForQueued }, { setKnock }] = await Promise.all([
    import('./outboxKnock.ts'),
    import('../transport/presenceStatus.ts'),
    loadOutbox(),
  ]);
  knockForQueued(outbox, setKnock);
}
