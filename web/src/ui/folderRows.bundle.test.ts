import { describe, expect, it } from 'vitest';
import { folderRows } from './folderRows.ts';

interface T {
  id: string;
  from: string;
  folder?: string;
  batch?: string;
  bundle?: { id: string; count: number };
}

const drop = (id: string, count = 4) => ({ id, count });
const rows = (list: T[]) =>
  folderRows(list, (t) => t, (t) => t.from).map((r) =>
    r.kind === 'one'
      ? r.item.id
      : r.kind === 'folder'
        ? `${r.name}[${r.items.map((i) => i.id).join(',')}]`
        : `drop of ${r.count}[${r.items.map((i) => i.id).join(',')}]`,
  );

describe('folderRows with Drop bundles (H2)', () => {
  it('puts the files of one drop in one card, where its first file is', () => {
    expect(
      rows([
        { id: 'a1', from: 'a', bundle: drop('d1') },
        { id: 'loose', from: 'a' },
        { id: 'a2', from: 'a', bundle: drop('d1') },
        { id: 'a3', from: 'a', bundle: drop('d1') },
        { id: 'a4', from: 'a', bundle: drop('d1') },
      ]),
    ).toEqual(['drop of 4[a1,a2,a3,a4]', 'loose']);
  });

  it('keeps drops of other sends and other devices apart; a drop with one file here is a file', () => {
    expect(
      rows([
        { id: '1', from: 'a', bundle: drop('d1', 2) },
        { id: '2', from: 'z', bundle: drop('d1', 2) },
        { id: '3', from: 'a', bundle: drop('d2', 2) },
        { id: '4', from: 'a', bundle: drop('d1', 2) },
        { id: '5', from: 'a', bundle: drop('d2', 2) },
      ]),
    ).toEqual(['drop of 2[1,4]', '2', 'drop of 2[3,5]']);
  });

  it('a folder in a drop stays a folder card; the drop’s loose files make their own card', () => {
    expect(
      rows([
        { id: 'p1', from: 'a', folder: 'Photos', batch: 'b', bundle: drop('d') },
        { id: 'x1', from: 'a', bundle: drop('d') },
        { id: 'p2', from: 'a', folder: 'Photos', batch: 'b', bundle: drop('d') },
        { id: 'x2', from: 'a', bundle: drop('d') },
      ]),
    ).toEqual(['Photos[p1,p2]', 'drop of 4[x1,x2]']);
  });
});
