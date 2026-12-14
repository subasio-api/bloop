/**
 * Sends picked files to the computer: a sealed manifest (names and sizes), then each file's
 * sealed 1 MiB frames as separate requests, a few in flight at once (Safari can't stream a
 * request body, so parallel requests keep the Wi-Fi busy). Everything is sealed with the file
 * layer's WebAssembly (XChaCha20-Poly1305) under a key from the link's secret.
 */
import type { FileLayer } from '../transfer/fileLayer.ts';
import { CHUNK_LEN, Suite } from '../transfer/fileLayer.ts';
import type { BoostApi } from './api.ts';
import { randomTransferId, transferKey } from './keys.ts';
import { prefixed } from './wire.ts';

/** Frames of one file in flight at once (browsers open 6 connections to a host; one is left
 * for the offer check). */
export const IN_FLIGHT = 5;

export interface Picked {
  name: string;
  size: number;
  slice(start: number, end: number): Blob;
}

/** Sends `files`; `onBytes` hears each chunk's plain length as the computer takes it. */
export async function upload(
  api: BoostApi,
  layer: FileLayer,
  secret: Uint8Array,
  files: Picked[],
  onBytes: (n: number) => void,
): Promise<void> {
  const id = randomTransferId();
  const key = transferKey(secret, id);
  const writer = new layer.ManifestWriter(key, Suite.xchacha20Poly1305);
  for (const f of files) writer.addFile([f.name], BigInt(f.size));
  writer.finish();
  const frames: Uint8Array[] = [];
  for (let f = writer.nextFrame(); f; f = writer.nextFrame()) frames.push(f);
  writer.free();
  await api.putManifest(id, prefixed(frames));
  for (const [number, file] of files.entries())
    await sendFile(api, layer, key, id, number, file, onBytes);
}

async function sendFile(
  api: BoostApi,
  layer: FileLayer,
  key: Uint8Array,
  id: Uint8Array,
  number: number,
  file: Picked,
  onBytes: (n: number) => void,
): Promise<void> {
  const sealer = new layer.FileSealer(
    key,
    BigInt(number),
    Suite.xchacha20Poly1305,
    new Uint8Array(),
  );
  const flying = new Set<Promise<void>>();
  let failed: unknown;
  // The next chunk is read from disk while this one is sealed and sent.
  const read = (at: number) =>
    at < file.size
      ? file.slice(at, Math.min(file.size, at + CHUNK_LEN)).arrayBuffer()
      : Promise.resolve(null);
  let ahead = read(0);
  try {
    for (let index = 0, at = 0; ; index++) {
      if (failed) throw failed;
      const bytes = await ahead;
      const last = bytes === null;
      let frame: Uint8Array;
      let plain = 0;
      if (last) frame = sealer.finish();
      else {
        plain = bytes.byteLength;
        at += plain;
        ahead = read(at);
        frame = sealer.sealChunk(new Uint8Array(bytes));
      }
      const sent: Promise<void> = api.putFrame(id, number, index, frame).then(
        () => {
          flying.delete(sent);
          onBytes(plain);
        },
        (e: unknown) => {
          flying.delete(sent);
          failed ??= e;
        },
      );
      flying.add(sent);
      if (flying.size >= IN_FLIGHT) await Promise.race(flying);
      if (last) break;
    }
    await Promise.all(flying);
    if (failed) throw failed;
  } finally {
    ahead.catch(() => {});
    sealer.free();
  }
}
