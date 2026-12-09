import { chunks } from '../lib/transfer.ts';
import type { NativeEntry } from '../platform/nativeFiles.ts';
import type { NativeTransfers } from '../platform/nativeTransfer.ts';

/**
 * A file the person picked or dropped in the desktop app: a path that Rust reads, never a `File`.
 * It can go over iroh to another app, or the old way (read piece by piece) to anyone else.
 */
export interface NativeFile {
  path: string;
  name: string;
  size: number;
  /** Unknown for a path; kept so it reads like a `File` where only name, size and type matter. */
  type: '';
}

/** What can be sent: a browser `File`, or a picked path in the app. */
export type Outgoing = File | NativeFile;

export const isNative = (f: Outgoing): f is NativeFile => !(f instanceof Blob);

/** The files among picked or dropped entries (folders go only once folder sending exists). */
export const nativeFiles = (entries: NativeEntry[]): NativeFile[] =>
  entries
    .filter((e) => !e.isDirectory)
    .map((e) => ({ path: e.path, name: e.name, size: e.size, type: '' }));

const need = (api: NativeTransfers | null): NativeTransfers => {
  if (!api) throw new Error('this device cannot read file paths');
  return api;
};

/** A picked file's BLAKE3 hash, read by the app (a `File` is hashed in the storage worker). */
export const hashNative = (f: NativeFile, api: NativeTransfers | null): Promise<string> =>
  need(api).hash(f.path);

/** The file's bytes from `from`, in pieces of `size` (the last may be shorter). */
export async function* readChunks(
  f: Outgoing,
  from: number,
  size: number,
  api: NativeTransfers | null,
): AsyncGenerator<Uint8Array> {
  if (!isNative(f)) {
    yield* chunks(f, from, size);
    return;
  }
  const native = need(api);
  for (let at = from; at < f.size; ) {
    const piece = await native.read(f.path, at, Math.min(size, f.size - at));
    // Shorter than listed: it changed after it was picked. The receiver's hash check would refuse it anyway.
    if (!piece.length) throw new Error('the file got shorter while it was being sent');
    yield piece;
    at += piece.length;
  }
}
