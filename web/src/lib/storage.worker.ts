/// <reference lib="webworker" />
// OPFS with sync access handles: the one OPFS write API that works in Chrome, Firefox and Safari (incl. iOS).
import * as Comlink from 'comlink';
import { createBLAKE3 } from 'hash-wasm';

interface SyncHandle {
  getSize(): number;
  read(buf: Uint8Array, opts: { at: number }): number;
  write(buf: Uint8Array, opts: { at: number }): number;
  flush(): void;
  close(): void;
}

const handles = new Map<string, Promise<SyncHandle>>();
const dir = () => navigator.storage.getDirectory();

function handle(name: string): Promise<SyncHandle> {
  let h = handles.get(name);
  if (!h) {
    h = dir()
      .then((d) => d.getFileHandle(name, { create: true }))
      .then((f) =>
        (
          f as unknown as { createSyncAccessHandle(): Promise<SyncHandle> }
        ).createSyncAccessHandle(),
      );
    handles.set(name, h);
  }
  return h;
}

async function digest(read: (buf: Uint8Array, at: number) => Promise<number>, size: number) {
  const b3 = await createBLAKE3();
  const buf = new Uint8Array(1 << 20);
  for (let at = 0; at < size;) {
    const n = await read(buf, at);
    if (!n) break;
    b3.update(buf.subarray(0, n));
    at += n;
  }
  return b3.digest();
}

const api = {
  async size(name: string) {
    return (await handle(name)).getSize();
  },
  async write(name: string, offset: number, bytes: Uint8Array) {
    (await handle(name)).write(bytes, { at: offset });
  },
  async hash(name: string) {
    const h = await handle(name);
    h.flush();
    const result = await digest(async (buf, at) => h.read(buf, { at }), h.getSize());
    // Done writing: release the lock so the main thread can read the file to save it.
    h.close();
    handles.delete(name);
    return result;
  },
  async remove(name: string) {
    const h = handles.get(name);
    handles.delete(name);
    if (h) (await h).close();
    await (await dir()).removeEntry(name).catch(() => {});
  },
  /** Sender side: BLAKE3 of a picked file, read from disk in 1 MB blocks. */
  async hashFile(file: Blob) {
    return digest(async (buf, at) => {
      const b = new Uint8Array(await file.slice(at, at + buf.length).arrayBuffer());
      buf.set(b);
      return b.length;
    }, file.size);
  },
};

export type StorageApi = typeof api;
Comlink.expose(api);
