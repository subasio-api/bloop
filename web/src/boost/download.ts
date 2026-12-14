/**
 * Fetches what the computer offers: its sealed manifest, then each file as one streamed response
 * of sealed frames (a few files at once), opened in order with the file layer's WebAssembly and
 * kept in a chunk store until the person saves the file.
 */
import { hexToBytes } from '@noble/hashes/utils.js';
import type { FileLayer } from '../transfer/fileLayer.ts';
import type { BoostApi } from './api.ts';
import { BoostError } from './api.ts';
import { transferKey } from './keys.ts';
import type { ChunkStore } from './store.ts';
import { FrameReader } from './wire.ts';

/** The longest frame: a full chunk with the XChaCha20 nonce (`MAX_FRAME_LEN` in Rust). */
const MAX_FRAME = 2 + 24 + (1 << 20) + 16;
/** Files fetched at once. */
export const PARALLEL = 3;

export interface OfferedFile {
  number: number;
  /** Folder names, then its name. */
  path: string[];
  size: number;
}

export interface Offer {
  id: string;
  key: Uint8Array;
  files: OfferedFile[];
}

/** Opens an offer's manifest; null if nothing is offered. */
export async function readOffer(
  api: BoostApi,
  layer: FileLayer,
  secret: Uint8Array,
): Promise<Offer | null> {
  const got = await api.offer();
  if (!got) return null;
  const key = transferKey(secret, hexToBytes(got.id));
  const reader = new layer.ManifestReader(key);
  const frames = new FrameReader(MAX_FRAME).push(got.manifest);
  const files: OfferedFile[] = [];
  try {
    for (const frame of frames) {
      reader.open(frame);
      for (let e = reader.nextEntry(); e; e = reader.nextEntry()) {
        if (!e.isFolder)
          files.push({ number: Number(e.number), path: e.path, size: Number(e.size) });
        e.free();
      }
    }
    if (!reader.isComplete())
      throw new BoostError('The computer’s list of files didn’t check out.');
  } finally {
    reader.free();
  }
  return { id: got.id, key, files };
}

/** Fetches and opens one file into `store`; returns it whole once its end frame checks out. */
export async function downloadFile(
  api: BoostApi,
  layer: FileLayer,
  offer: Offer,
  file: OfferedFile,
  store: ChunkStore,
  onBytes: (n: number) => void,
): Promise<Blob> {
  const body = await api.down(offer.id, file.number);
  const opener = new layer.FileOpener(offer.key, BigInt(file.number), new Uint8Array());
  const frames = new FrameReader(MAX_FRAME);
  const name = `${offer.id}/${file.number}`;
  let chunks = 0;
  let ended = false;
  const reader = body.getReader();
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      for (const frame of frames.push(value)) {
        if (ended) throw new BoostError('The computer sent more than the file.');
        let plain: Uint8Array | undefined;
        try {
          plain = opener.open(frame);
        } catch {
          throw new BoostError(
            `A piece of ${file.path.at(-1)} didn’t check out, so it was not kept.`,
          );
        }
        if (plain === undefined) {
          ended = true;
          continue;
        }
        await store.put(name, chunks++, plain);
        onBytes(plain.length);
      }
    }
    if (!ended || !frames.empty)
      throw new BoostError(`${file.path.at(-1)} arrived cut short. Try again.`);
    const summary = opener.finish();
    const len = Number(summary.len);
    summary.free();
    if (len !== file.size)
      throw new BoostError(`${file.path.at(-1)} isn’t the size the computer listed.`);
    return await store.blob(name, chunks);
  } finally {
    reader.releaseLock();
    opener.free();
  }
}
