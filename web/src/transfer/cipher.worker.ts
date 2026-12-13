/// <reference lib="webworker" />
// Encryption for the sending side and the relay, off the main thread. (Incoming file chunks are opened
// by the storage worker, right where they are written.)
import * as Comlink from 'comlink';
import { openFrame, sealFrame, type ChannelId } from '../lib/relayChannel.ts';
import { packer } from '../lib/deflate.ts';
import { dataSealer, type DataSealer } from './sealed.ts';

const sealers = new Map<string, DataSealer>();
const give = (bytes: Uint8Array) => Comlink.transfer(bytes, [bytes.buffer]);

const api = {
  /** One per transfer attempt: its own key, its own nonce counter; `z`: chunks are packed (`deflate.ts`). */
  start(id: string, key: CryptoKey, dir: 0 | 1, tag: Uint8Array, z = false) {
    sealers.set(id, dataSealer(key, dir, tag, z ? packer() : undefined));
  },
  async seal(id: string, chunk: Uint8Array) {
    const seal = sealers.get(id);
    if (!seal) throw new Error('no key for this transfer');
    return give(await seal(chunk));
  },
  end(id: string) {
    sealers.delete(id);
  },
  async sealRelay(key: CryptoKey, ch: ChannelId, bytes: Uint8Array) {
    return give(await sealFrame(key, ch, bytes));
  },
  async openRelay(key: CryptoKey, frame: Uint8Array) {
    const { ch, bytes } = await openFrame(key, frame);
    return Comlink.transfer({ ch, bytes }, [bytes.buffer]);
  },
};

export type CipherApi = typeof api;
Comlink.expose(api);
