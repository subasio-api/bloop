/** The page's side of the cipher worker. Buffers are handed over, not copied: don't reuse them. */
import * as Comlink from 'comlink';
import type { ChannelId } from '../lib/relayChannel.ts';
import type { CipherApi } from './cipher.worker.ts';

let worker: Comlink.Remote<CipherApi> | undefined;
const remote = () =>
  (worker ??= Comlink.wrap<CipherApi>(
    new Worker(new URL('./cipher.worker.ts', import.meta.url), { type: 'module' }),
  ));

const give = (bytes: Uint8Array) => Comlink.transfer(bytes, [bytes.buffer]);

export const cipher = {
  start: (id: string, key: CryptoKey, dir: 0 | 1, tag: Uint8Array, z?: boolean) =>
    remote().start(id, key, dir, tag, z),
  seal: (id: string, chunk: Uint8Array) => remote().seal(id, give(chunk)),
  end: (id: string) => remote().end(id),
  sealRelay: (key: CryptoKey, ch: ChannelId, bytes: Uint8Array) =>
    remote().sealRelay(key, ch, give(bytes)),
  openRelay: (key: CryptoKey, frame: Uint8Array) => remote().openRelay(key, give(frame)),
};
