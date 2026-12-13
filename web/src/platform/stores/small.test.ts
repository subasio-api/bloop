import { describe, expect, it } from 'vitest';
import type { Backend } from './backend.ts';
import { memoryChunks } from './chunkDbs.ts';
import { chunkStore } from './chunkStore.ts';
import { withSmallFiles } from './small.ts';

/** A disk that remembers what was asked of it. */
function fakeDisk() {
  const inner = chunkStore('opfs', memoryChunks());
  const touched: string[] = [];
  const disk: Backend = {
    kind: 'opfs',
    size: (n) => (touched.push(n), inner.size(n)),
    write: (n, o, b) => (touched.push(n), inner.write(n, o, b)),
    file: (n) => (touched.push(n), inner.file(n)),
    remove: (n) => (touched.push(n), inner.remove(n)),
    names: () => inner.names(),
  };
  return { disk, touched };
}

const bytes = (n: number, v = 1) => new Uint8Array(n).fill(v);
const limits = { file: 1000, total: 2500 };

describe('small files in memory', () => {
  it('keeps a small file off the disk, from first byte to removal', async () => {
    const { disk, touched } = fakeDisk();
    const s = withSmallFiles(disk, chunkStore('memory', memoryChunks()), limits);
    s.expect('a', 600);
    expect(await s.size('a')).toBe(0);
    await s.write('a', 0, bytes(400));
    await s.write('a', 400, bytes(200, 2));
    expect(await s.size('a')).toBe(600);
    const file = await s.file('a');
    expect(file.size).toBe(600);
    expect(new Uint8Array(await file.arrayBuffer())[500]).toBe(2);
    expect(await s.names()).toEqual(['a']);
    await s.remove('a');
    expect(await s.names()).toEqual([]);
    expect(touched).toEqual([]);
  });

  it('sends a big file, or one that would pass the total, to the disk', async () => {
    const { disk, touched } = fakeDisk();
    const s = withSmallFiles(disk, chunkStore('memory', memoryChunks()), limits);
    s.expect('big', 1001);
    await s.write('big', 0, bytes(10));
    expect(touched).toContain('big');
    for (const name of ['a', 'b']) {
      s.expect(name, 900);
      await s.write(name, 0, bytes(5));
    }
    s.expect('c', 900);
    await s.write('c', 0, bytes(5));
    expect(touched.filter((n) => n === 'c')).toHaveLength(1);
    expect(touched).not.toContain('a');
    expect(touched).not.toContain('b');
  });

  it('gives room back when a file is removed', async () => {
    const { disk, touched } = fakeDisk();
    const s = withSmallFiles(disk, chunkStore('memory', memoryChunks()), limits);
    s.expect('a', 900);
    s.expect('b', 900);
    await s.remove('a');
    s.expect('c', 900);
    await s.write('c', 0, bytes(3));
    expect(touched).toEqual([]);
  });

  it('leaves a file already begun on the disk where it is, and never moves a small one out', async () => {
    const { disk, touched } = fakeDisk();
    const s = withSmallFiles(disk, chunkStore('memory', memoryChunks()), limits);
    await s.write('old', 0, bytes(10));
    s.expect('old', 50);
    await s.write('old', 10, bytes(10));
    expect(await s.size('old')).toBe(20);
    expect(touched.filter((n) => n === 'old')).toHaveLength(3);
    s.expect('a', 50);
    await s.write('a', 0, bytes(10));
    s.expect('a', 5000);
    await s.write('a', 10, bytes(10));
    expect(await s.size('a')).toBe(20);
    expect(touched).not.toContain('a');
  });

  it('does nothing where the disk already is memory', async () => {
    const memory = chunkStore('memory', memoryChunks());
    const s = withSmallFiles(memory, chunkStore('memory', memoryChunks()), limits);
    s.expect('a', 10);
    await s.write('a', 0, bytes(10));
    expect(await memory.size('a')).toBe(10);
  });
});
