import { describe, expect, it } from 'vitest';
import { FolderSaver, type SaveDir } from './folderSave.ts';

/** A folder in memory: names to sub-folders or file text. */
type Tree = Map<string, Tree | string>;

function memDir(tree: Tree): SaveDir {
  return {
    has: async (name) => tree.has(name),
    folder: async (name) => {
      let sub = tree.get(name);
      if (typeof sub === 'string') throw new Error('a file is in the way');
      if (!sub) tree.set(name, (sub = new Map()));
      return memDir(sub);
    },
    write: async (name, file) => {
      if (tree.has(name)) throw new Error('would write over');
      tree.set(name, await file.text());
    },
  };
}

const at = (tree: Tree, path: string) =>
  path.split('/').reduce<Tree | string | undefined>((t, p) => (t instanceof Map ? t.get(p) : undefined), tree);

describe('FolderSaver', () => {
  it('keeps the folder structure', async () => {
    const root: Tree = new Map();
    const s = new FolderSaver(memDir(root));
    expect(await s.save('Trip', 'a.txt', new Blob(['A']))).toBe('Trip/a.txt');
    expect(await s.save('Trip/day 1/x', 'b.txt', new Blob(['B']))).toBe('Trip/day 1/x/b.txt');
    expect(at(root, 'Trip/a.txt')).toBe('A');
    expect(at(root, 'Trip/day 1/x/b.txt')).toBe('B');
  });

  it('keeps both when the top folder is there already, and never mixes into it', async () => {
    const old: Tree = new Map([['a.txt', 'old']]);
    const root: Tree = new Map([['Trip', old]]);
    const s = new FolderSaver(memDir(root));
    expect(await s.save('Trip', 'a.txt', new Blob(['new']))).toBe('Trip (1)/a.txt');
    expect(await s.save('Trip/in', 'b.txt', new Blob(['B']))).toBe('Trip (1)/in/b.txt');
    expect(at(root, 'Trip/a.txt')).toBe('old');
    expect(at(root, 'Trip (1)/a.txt')).toBe('new');
  });

  it('keeps both files when two have one name', async () => {
    const root: Tree = new Map();
    const s = new FolderSaver(memDir(root));
    await s.save('F', 'same.txt', new Blob(['1']));
    expect(await s.save('F', 'same.txt', new Blob(['2']))).toBe('F/same (1).txt');
    expect(await s.save('F', 'same.txt', new Blob(['3']))).toBe('F/same (2).txt');
    expect(at(root, 'F/same.txt')).toBe('1');
    expect(at(root, 'F/same (2).txt')).toBe('3');
  });

  it('refuses unsafe paths and writes nothing', async () => {
    const root: Tree = new Map();
    const s = new FolderSaver(memDir(root));
    for (const bad of ['../up', '/abs', 'C:/x', 'a\\..\\b', 'a/../b', ''])
      await expect(s.save(bad, 'x.txt', new Blob(['x']))).rejects.toThrow('unsafe');
    expect(root.size).toBe(0);
  });

  it('cleans names for this file system', async () => {
    const root: Tree = new Map();
    const s = new FolderSaver(memDir(root));
    expect(await s.save('ab:c', 'c<d>.txt', new Blob(['x']))).toBe('ab_c/c_d_.txt');
    expect(await s.save('con', 'nul.txt', new Blob(['x']))).toBe('_con/_nul.txt');
  });
});
