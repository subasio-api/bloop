import { folderOfPath } from '../lib/relPath.ts';
import { chunks } from '../lib/transfer.ts';
import { baseName, type NativeEntry } from '../platform/nativeFiles.ts';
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

/** Folders of files found by walking a dropped folder (a `File` read that way has no relative path). */
const folders = new WeakMap<Outgoing, string>();

/** Marks a file as sitting at `folder` inside a sent folder (an unsafe path is ignored). */
export function inFolder<F extends Outgoing>(file: F, relativePath: string): F {
  const folder = folderOfPath(relativePath);
  if (folder) folders.set(file, folder);
  return file;
}

/** The folder a file sits in inside a picked or dropped folder, if it came in one. */
export function folderOf(f: Outgoing): string | undefined {
  const marked = folders.get(f);
  if (marked) return marked;
  return f instanceof File && f.webkitRelativePath ? folderOfPath(f.webkitRelativePath) : undefined;
}

/** Files sent as originals behind a preview: offered with `hold`, so the receiver must say yes. */
const heldBack = new WeakSet<Outgoing>();

/** Marks a file as an original to send only on the receiver's request. */
export function holdBack<F extends Outgoing>(file: F): F {
  heldBack.add(file);
  return file;
}

export const isHeldBack = (f: Outgoing): boolean => heldBack.has(f);

/** The files among picked or dropped entries (a folder's files come from [`nativeFilesAndFolders`]). */
export const nativeFiles = (entries: NativeEntry[]): NativeFile[] =>
  entries
    .filter((e) => !e.isDirectory)
    .map((e) => ({ path: e.path, name: e.name, size: e.size, type: '' }));

/**
 * Picked or dropped entries as files to send: a folder becomes the files inside it, each marked
 * with the folders it sat in (as for a folder picked in a browser), so each goes app to app on its
 * own and lands in the same folders. A folder that can't be listed is left out.
 */
export async function nativeFilesAndFolders(
  entries: NativeEntry[],
  api: Pick<NativeTransfers, 'list'> | null,
): Promise<NativeFile[]> {
  const out = nativeFiles(entries);
  for (const folder of entries.filter((e) => e.isDirectory)) {
    const listed = await api?.list(folder.path).catch(() => []);
    for (const f of listed ?? []) {
      out.push(inFolder({ path: f.path, name: baseName(f.relative), size: f.size, type: '' }, f.relative));
    }
  }
  return out;
}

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
