/**
 * The wire format of one file chunk, [4-byte transfer tag][8-byte counter][ciphertext + GCM tag], and
 * keeping a few chunks in encryption at once. Pure: the workers use it, and so do the tests.
 */
import { Sealer, Stream } from '../lib/appCrypto.ts';

export type DataSealer = (chunk: Uint8Array) => Promise<Uint8Array<ArrayBuffer>>;

/**
 * `dir` is the sender's direction. With `pack` (`deflate.ts`) each chunk is packed first; packing
 * runs alongside, sealing strictly in the order the chunks came, as the counters must.
 */
export function dataSealer(
  key: CryptoKey,
  dir: 0 | 1,
  tag: Uint8Array,
  pack?: (chunk: Uint8Array) => Promise<Uint8Array>,
): DataSealer {
  const sealer = new Sealer(key, dir, Stream.data);
  const framed = async (sealing: Promise<Uint8Array>) => {
    const frame = await sealing;
    const out = new Uint8Array(4 + frame.length);
    out.set(tag);
    out.set(frame, 4);
    return out;
  };
  // Unpacked, each chunk takes its counter at once and several are encrypted together.
  if (!pack) return (chunk) => framed(sealer.seal(chunk));
  // Packed, a chunk takes its counter once it and every chunk before it is packed; the encrypting
  // still overlaps. (Wrapped, so waiting for the counter doesn't wait for the encryption.)
  let tail: Promise<unknown> = Promise.resolve();
  return (chunk) => {
    const packed = pack(chunk);
    const counted = tail.then(async () => ({ sealing: sealer.seal(await packed) }));
    tail = counted.catch(() => {});
    return framed(counted.then((c) => c.sealing));
  };
}

/** How many chunks are being encrypted at once: the next is ready when the link wants it. */
const AHEAD = 4;

/** `f` applied to each item, a few at a time, results in the original order. */
export async function* ahead<T, R>(
  items: AsyncIterable<T>,
  f: (item: T) => Promise<R>,
  most = AHEAD,
): AsyncGenerator<R> {
  const running: Promise<R>[] = [];
  for await (const item of items) {
    const result = f(item);
    // If the loop is left early, nobody reads the rest: their failures don't matter any more.
    result.catch(() => {});
    running.push(result);
    if (running.length >= most) yield await running.shift()!;
  }
  while (running.length) yield await running.shift()!;
}
