import { describe, expect, it } from 'vitest';
import { folderRows } from './folderRows.ts';

interface T {
  id: string;
  from: string;
  folder?: string;
  batch?: string;
}

const rows = (list: T[]) =>
  folderRows(list, (t) => t, (t) => t.from).map((r) =>
    r.kind === 'one' ? r.item.id : `${r.kind === 'folder' ? r.name : 'drop'}[${r.items.map((i) => i.id).join(',')}]`,
  );

describe('folderRows', () => {
  it('puts the files of one sent folder in one row, where its first file is', () => {
    expect(
      rows([
        { id: 'loose', from: 'a' },
        { id: 'p1', from: 'a', folder: 'Photos', batch: 'b1' },
        { id: 'x', from: 'a' },
        { id: 'p2', from: 'a', folder: 'Photos/2024', batch: 'b1' },
      ]),
    ).toEqual(['loose', 'Photos[p1,p2]', 'x']);
  });

  it('keeps folders of other sends and other devices apart, and two top folders of one send', () => {
    expect(
      rows([
        { id: '1', from: 'a', folder: 'Photos', batch: 'b1' },
        { id: '2', from: 'a', folder: 'Photos', batch: 'b2' },
        { id: '3', from: 'z', folder: 'Photos', batch: 'b1' },
        { id: '4', from: 'a', folder: 'Music', batch: 'b1' },
      ]),
    ).toEqual(['Photos[1]', 'Photos[2]', 'Photos[3]', 'Music[4]']);
  });

  it('a file with a folder but no batch is shown on its own', () => {
    expect(rows([{ id: '1', from: 'a', folder: 'Photos' }])).toEqual(['1']);
  });
});
