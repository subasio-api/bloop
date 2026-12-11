/**
 * Tests only: `idb-keyval` over a Map, with transactions as IndexedDB runs them on one store (one
 * read-write at a time, each request answered later). Use as `vi.doMock('idb-keyval', () => fakeIdb(map))`.
 */
type Tx = { oncomplete?: () => void };

export function fakeIdb(stored: Map<string, unknown>) {
  let queue: Promise<unknown> = Promise.resolve();
  const useStore = (_mode: string, cb: (store: unknown) => unknown) => {
    const run = queue.then(() => {
      const transaction: Tx = {};
      const store = {
        transaction,
        get(k: string) {
          const req: { result?: unknown; onsuccess?: () => void } = {};
          setTimeout(() => {
            req.result = stored.get(k);
            req.onsuccess?.();
            setTimeout(() => transaction.oncomplete?.());
          });
          return req;
        },
        put: (v: unknown, k: string) => void stored.set(k, v),
      };
      return cb(store);
    });
    queue = run.catch(() => {});
    return run;
  };
  return {
    createStore: () => useStore,
    promisifyRequest: (tx: Tx) => new Promise<void>((resolve) => (tx.oncomplete = resolve)),
    get: async (k: string) => stored.get(k),
    set: async (k: string, v: unknown) => void stored.set(k, v),
    del: async (k: string) => void stored.delete(k),
    values: async () => [...stored.values()],
  };
}
