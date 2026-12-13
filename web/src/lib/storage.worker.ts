/// <reference lib="webworker" />
// Received files and hashing, off the main thread.
import * as Comlink from 'comlink';
import { createBLAKE3 } from 'hash-wasm';
import { Opener, REPLAYED, Stream } from './appCrypto.ts';
import { unpack } from './deflate.ts';
import { DAMAGED } from './transferErrors.ts';
import { memoryChunks } from '../platform/stores/chunkDbs.ts';
import { chunkStore } from '../platform/stores/chunkStore.ts';
import { openBackend } from '../platform/stores/open.ts';
import { withSmallFiles, type Storing } from '../platform/stores/small.ts';

const hashers = new Map<string, Awaited<ReturnType<typeof createBLAKE3>>>();
/** The key of each file arriving encrypted, by its name in the store. */
const openers = new Map<string, { opener: Opener; z: boolean }>();
let backend: Promise<Storing> | undefined;
const store = () =>
  (backend ??= openBackend().then((disk) => withSmallFiles(disk, chunkStore('memory', memoryChunks()))));

async function digest(file: Blob) {
  const b3 = await createBLAKE3();
  for (let at = 0; at < file.size; at += 1 << 20)
    b3.update(new Uint8Array(await file.slice(at, at + (1 << 20)).arrayBuffer()));
  return b3.digest();
}

const api = {
  async kind() {
    return (await store()).kind;
  },
  async size(name: string) {
    return (await store()).size(name);
  },
  async write(name: string, offset: number, bytes: Uint8Array) {
    await (await store()).write(name, offset, bytes);
  },
  /**
   * `dir` is the sender's direction; `size` is the file's (a small one is kept in memory, see
   * `withSmallFiles`); `z`: its chunks are packed (`transfer/deflate.ts`).
   */
  async openWith(name: string, key: CryptoKey, dir: 0 | 1, size?: number, z = false) {
    openers.set(name, { opener: new Opener(key, dir, Stream.data, true), z });
    if (size !== undefined) (await store()).expect(name, size);
  },
  /**
   * Decrypts a chunk and writes it; returns how many bytes of the file it held, at most `most`. A
   * chunk that fails its check, or comes after a missing one, is refused and nothing is written. One
   * that arrived already (sent again after a route change) is skipped: 0.
   */
  async writeSealed(name: string, offset: number, frame: Uint8Array, most: number) {
    const o = openers.get(name);
    if (!o) throw new Error('no key for this transfer');
    let plain: Uint8Array;
    try {
      plain = await o.opener.open(frame.subarray(4));
      if (o.z) plain = await unpack(plain, most);
    } catch (e) {
      if (String(e).includes(REPLAYED)) return 0;
      throw new DOMException(String(e), DAMAGED);
    }
    if (plain.length > most) throw new DOMException('a chunk runs past the end of the file', DAMAGED);
    await (await store()).write(name, offset, plain);
    return plain.length;
  },
  /** Also closes the file for writing, so it can be read and saved. */
  async hash(name: string) {
    openers.delete(name);
    return digest(await (await store()).file(name));
  },
  async file(name: string) {
    return (await store()).file(name);
  },
  async remove(name: string) {
    openers.delete(name);
    await (await store()).remove(name);
  },
  async names() {
    return (await store()).names();
  },
  /** Sender side: the main thread reads the file and streams blocks in, so a File never enters the worker. */
  async hashStart(id: string) {
    hashers.set(id, await createBLAKE3());
  },
  hashPart(id: string, bytes: Uint8Array) {
    hashers.get(id)!.update(bytes);
  },
  hashEnd(id: string) {
    const h = hashers.get(id)!;
    hashers.delete(id);
    return h.digest();
  },
  hashAbort(id: string) {
    hashers.delete(id);
  },
  /** What the browser will let us store, so a too-big file can be refused up front with a clear reason. */
  async quota() {
    const e = await navigator.storage.estimate();
    return { quota: e.quota ?? 0, usage: e.usage ?? 0 };
  },
};

export type StorageApi = typeof api;
Comlink.expose(api);
