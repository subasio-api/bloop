import { deviceKind, isIOS } from './device.ts';

/** A file input can pick a whole folder here (iPhone and iPad can't). */
export const canPickFolder = (): boolean =>
  typeof document !== 'undefined' &&
  'webkitdirectory' in document.createElement('input') &&
  !isIOS(deviceKind());

/** What the browser hands over for a dropped item (`webkitGetAsEntry`, in every current browser). */
interface Entry {
  isFile: boolean;
  isDirectory: boolean;
  fullPath: string;
  file?(ok: (f: File) => void, fail: (e: unknown) => void): void;
  createReader?(): { readEntries(ok: (e: Entry[]) => void, fail: (e: unknown) => void): void };
}

/** A dropped file and its path inside the drop (`/Photos/2024/cat.jpg`; `/cat.jpg` on its own). */
export interface Dropped {
  file: File;
  path: string;
}

/**
 * The files of a drop, including the files inside any dropped folder at any depth, each with its
 * path. The entries must be taken while the drop event runs, so call this from its handler.
 */
export function droppedFiles(dt: DataTransfer | null): Promise<Dropped[]> {
  if (!dt) return Promise.resolve([]);
  const entries = [...dt.items]
    .filter((i) => i.kind === 'file')
    .map((i) => (i as DataTransferItem & { webkitGetAsEntry?(): Entry | null }).webkitGetAsEntry?.() ?? null);
  // No folders: the files as they were dropped.
  if (!entries.some((e) => e?.isDirectory))
    return Promise.resolve([...dt.files].map((file) => ({ file, path: `/${file.name}` })));
  return Promise.all(entries.map((e) => (e ? walk(e) : []))).then((lists) => lists.flat());
}

async function walk(e: Entry): Promise<Dropped[]> {
  if (e.isFile && e.file) {
    const file = await new Promise<File>((ok, fail) => e.file!(ok, fail));
    return [{ file, path: e.fullPath }];
  }
  if (!e.isDirectory || !e.createReader) return [];
  const reader = e.createReader();
  const inside: Entry[] = [];
  // Each read gives the next few (Chromium: 100); an empty one means the folder is done.
  for (;;) {
    const some = await new Promise<Entry[]>((ok, fail) => reader.readEntries(ok, fail));
    if (!some.length) break;
    inside.push(...some);
  }
  const lists = [];
  // One at a time: a folder of thousands would otherwise open thousands of reads at once.
  for (const child of inside) lists.push(await walk(child));
  return lists.flat();
}
