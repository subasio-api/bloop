import { topFolder } from '../lib/relPath.ts';

/** Where a listed file came from or went: its folder and batch when it was part of a sent folder. */
interface InFolder {
  folder?: string;
  batch?: string;
}

/** One row of a list: a file on its own, or every file of one sent folder together. */
export type Row<T> = { kind: 'one'; item: T } | { kind: 'folder'; key: string; name: string; items: T[] };

/**
 * Groups the files of each sent folder into one row, where its first file is in the list; other
 * files stay as they are. `who` tells devices apart (two people may send folders with one name).
 */
export function folderRows<T>(list: T[], of: (t: T) => InFolder | undefined, who: (t: T) => string): Row<T>[] {
  const rows: Row<T>[] = [];
  const groups = new Map<string, Extract<Row<T>, { kind: 'folder' }>>();
  for (const item of list) {
    const f = of(item);
    if (!f?.batch || !f.folder) {
      rows.push({ kind: 'one', item });
      continue;
    }
    const name = topFolder(f.folder);
    const key = `${who(item)}\n${f.batch}\n${name}`;
    const group = groups.get(key);
    if (group) group.items.push(item);
    else {
      const made = { kind: 'folder' as const, key, name, items: [item] };
      groups.set(key, made);
      rows.push(made);
    }
  }
  return rows;
}
