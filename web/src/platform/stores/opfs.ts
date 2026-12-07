/// <reference lib="webworker" />
// OPFS with sync access handles: the one OPFS write API that works in Chrome, Firefox and Safari
// (incl. iOS). Only usable inside a worker.
import type { Backend } from './backend.ts';

interface SyncHandle {
  getSize(): number;
  write(buf: Uint8Array, opts: { at: number }): number;
  flush(): void;
  close(): void;
}

type Dir = FileSystemDirectoryHandle & { keys(): AsyncIterable<string> };

export async function opfsStore(): Promise<Backend> {
  const dir = (await navigator.storage.getDirectory()) as Dir;
  const handles = new Map<string, Promise<SyncHandle>>();

  function handle(name: string): Promise<SyncHandle> {
    let h = handles.get(name);
    if (!h) {
      h = dir
        .getFileHandle(name, { create: true })
        .then((f) =>
          (
            f as unknown as { createSyncAccessHandle(): Promise<SyncHandle> }
          ).createSyncAccessHandle(),
        );
      handles.set(name, h);
    }
    return h;
  }

  /** Releases the lock, so the file can be read. */
  async function close(name: string) {
    const h = handles.get(name);
    handles.delete(name);
    if (!h) return;
    const open = await h;
    open.flush();
    open.close();
  }

  const store: Backend = {
    kind: 'opfs',
    size: async (name) => (await handle(name)).getSize(),
    async write(name, offset, bytes) {
      (await handle(name)).write(bytes, { at: offset });
    },
    async file(name) {
      await close(name);
      return (await dir.getFileHandle(name)).getFile();
    },
    async remove(name) {
      await close(name).catch(() => {});
      await dir.removeEntry(name).catch(() => {});
    },
    async names() {
      const out: string[] = [];
      for await (const name of dir.keys()) out.push(name);
      return out;
    },
  };

  // Try it for real: some browsers have the API but refuse to use it. Each tab uses its own probe
  // file, because a sync handle locks the file for everyone else.
  const probe = `probe-${crypto.randomUUID()}`;
  try {
    await store.write(probe, 0, new Uint8Array(1));
    await store.file(probe);
  } finally {
    await store.remove(probe);
  }
  return store;
}
