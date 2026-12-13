import { topFolder } from '../lib/relPath.ts';

/** Where a listed file came from or went: its folder and batch when it was part of a sent folder,
 *  and its Drop bundle when it was one of several files sent together. */
interface InFolder {
  folder?: string;
  batch?: string;
  bundle?: { id: string; count: number };
}

/** One row of a list: a file on its own, every file of one sent folder, or every file of one drop. */
export type Row<T> =
  | { kind: 'one'; item: T }
  | { kind: 'folder'; key: string; name: string; items: T[] }
  | { kind: 'bundle'; key: string; count: number; items: T[] };

type Group<T> = Extract<Row<T>, { kind: 'folder' | 'bundle' }>;

/**
 * Groups the files of each sent folder into one row, and the other files of each drop into another,
 * where the group's first file is in the list; other files stay as they are. `who` tells devices
 * apart (two people may send folders with one name). A drop with only one file here stays a file.
 */
export function folderRows<T>(list: T[], of: (t: T) => InFolder | undefined, who: (t: T) => string): Row<T>[] {
  const rows: Row<T>[] = [];
  const groups = new Map<string, Group<T>>();
  const add = (key: string, item: T, make: () => Group<T>) => {
    const group = groups.get(key);
    if (group) return void group.items.push(item);
    const made = make();
    groups.set(key, made);
    rows.push(made);
  };
  for (const item of list) {
    const f = of(item);
    if (f?.batch && f.folder) {
      const name = topFolder(f.folder);
      const key = `${who(item)}\n${f.batch}\n${name}`;
      add(key, item, () => ({ kind: 'folder', key, name, items: [item] }));
    } else if (f?.bundle) {
      const key = `${who(item)}\n${f.bundle.id}`;
      const count = f.bundle.count;
      add(key, item, () => ({ kind: 'bundle', key, count, items: [item] }));
    } else rows.push({ kind: 'one', item });
  }
  return rows.map((r) => (r.kind === 'bundle' && r.items.length === 1 ? { kind: 'one', item: r.items[0] } : r));
}
