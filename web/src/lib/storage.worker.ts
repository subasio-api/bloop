/// <reference lib="webworker" />
// Received files and hashing, off the main thread.
import * as Comlink from 'comlink';
import { createBLAKE3 } from 'hash-wasm';
import type { Backend } from '../platform/stores/backend.ts';
import { openBackend } from '../platform/stores/open.ts';

const hashers = new Map<string, Awaited<ReturnType<typeof createBLAKE3>>>();
let backend: Promise<Backend> | undefined;
const store = () => (backend ??= openBackend());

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
  /** Also closes the file for writing, so it can be read and saved. */
  async hash(name: string) {
    return digest(await (await store()).file(name));
  },
  async file(name: string) {
    return (await store()).file(name);
  },
  async remove(name: string) {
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
