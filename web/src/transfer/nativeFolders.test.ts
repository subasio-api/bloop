import { describe, expect, it, vi } from 'vitest';
import type { NativeEvent, NativeTransfers } from '../platform/nativeTransfer.ts';
import { receiveIroh } from './iroh.ts';
import { Outbox } from './outbox.ts';
import { device } from './outboxRig.ts';
import { folderOf, nativeFilesAndFolders } from './outgoing.ts';

const folderEntry = { path: 'C:/pics/Trip', name: 'Trip', size: 0, isDirectory: true };
const fileEntry = { path: 'C:/pics/loose.txt', name: 'loose.txt', size: 5, isDirectory: false };
const listing = [
  { path: 'C:/pics/Trip/a.jpg', relative: 'Trip/a.jpg', size: 10 },
  { path: 'C:/pics/Trip/day 1/b.jpg', relative: 'Trip/day 1/b.jpg', size: 20 },
];

describe('a folder picked or dropped in the app', () => {
  it('becomes its files, each knowing the folders it sat in; loose files stay loose', async () => {
    const list = vi.fn(async () => listing);
    const files = await nativeFilesAndFolders([fileEntry, folderEntry], { list });
    expect(list).toHaveBeenCalledWith('C:/pics/Trip');
    expect(files.map((f) => [f.name, f.path, f.size, folderOf(f)])).toEqual([
      ['loose.txt', 'C:/pics/loose.txt', 5, undefined],
      ['a.jpg', 'C:/pics/Trip/a.jpg', 10, 'Trip'],
      ['b.jpg', 'C:/pics/Trip/day 1/b.jpg', 20, 'Trip/day 1'],
    ]);
  });

  it('leaves out a folder that cannot be listed, and still sends the rest', async () => {
    const list = vi.fn(async () => {
      throw new Error('not picked');
    });
    const files = await nativeFilesAndFolders([fileEntry, folderEntry], { list });
    expect(files.map((f) => f.name)).toEqual(['loose.txt']);
    expect(await nativeFilesAndFolders([folderEntry], null)).toEqual([]);
  });

  it('keeps its folders while it waits in the outbox, also after a reload', async () => {
    const d = device();
    const o = await d.open();
    for (const f of await nativeFilesAndFolders([folderEntry, fileEntry], { list: async () => listing })) {
      await o.queue('ann', f);
    }
    const again: Outbox = await d.open();
    const back = await Promise.all(again.for('ann').map((p) => again.file(p)));
    expect(back.map((f) => f && folderOf(f))).toEqual([undefined, 'Trip', 'Trip/day 1']);
    expect(back[2]).toMatchObject({ path: 'C:/pics/Trip/day 1/b.jpg', name: 'b.jpg', size: 20 });
  });

  it('keeps the folders of a browser file in the outbox too', async () => {
    const d = device();
    const o = await d.open();
    const f = new File(['x'], 'c.txt');
    Object.defineProperty(f, 'webkitRelativePath', { value: 'Docs/old/c.txt' });
    await o.queue('ann', f);
    const again = await d.open();
    const out = await again.file(again.for('ann')[0]);
    expect(out && folderOf(out)).toBe('Docs/old');
  });

  it('is saved in the same folders by the receiving app', async () => {
    const accept = vi.fn(async (...args: [string, string?, string?]) => {
      void args;
      return 'receive-1';
    });
    const api = {
      accept,
      listen: async (h: (e: NativeEvent) => void) => {
        queueMicrotask(() =>
          h({ id: 'receive-1', direction: 'receive', state: 'done', done: 1, total: 1, files: 1, error: null, saved: ['x'] }),
        );
        return () => {};
      },
    } as unknown as NativeTransfers;
    const done = await receiveIroh(api, 'ticket', { progress: () => {}, contact: 'ann', into: 'Trip/day 1' });
    expect(done).toEqual({ saved: ['x'] });
    expect(accept).toHaveBeenCalledWith('ticket', 'ann', 'Trip/day 1');
  });
});
