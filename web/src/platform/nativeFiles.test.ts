import { describe, expect, it, vi } from 'vitest';
import {
  baseName,
  describePaths,
  hasNativeFiles,
  pickNativeFiles,
  watchNativeDrops,
  type NativeApi,
  type NativeDragEvent,
} from './nativeFiles.ts';

const files: Record<string, { size: number; isDirectory: boolean }> = {
  'C:\\Users\\a\\report.pdf': { size: 1234, isDirectory: false },
  '/home/a/Photos': { size: 4096, isDirectory: true },
  '/home/a/notes.txt': { size: 5, isDirectory: false },
};

function fakeApi(picked: string[] | null = null) {
  let handler: ((e: NativeDragEvent) => void) | undefined;
  const unlisten = vi.fn();
  const api: NativeApi = {
    open: vi.fn(async () => picked),
    stat: vi.fn(async (p: string) => {
      const info = files[p];
      if (!info) throw new Error('not found');
      return info;
    }),
    onDragDrop: vi.fn(async (h) => {
      handler = h;
      return unlisten;
    }),
  };
  return { api, emit: (e: NativeDragEvent) => handler?.(e), unlisten };
}

describe('baseName', () => {
  it('takes the last piece of either kind of path', () => {
    expect(baseName('C:\\Users\\a\\report.pdf')).toBe('report.pdf');
    expect(baseName('/home/a/notes.txt')).toBe('notes.txt');
    expect(baseName('/home/a/Photos/')).toBe('Photos');
    expect(baseName('\\\\server\\share\\x.bin')).toBe('x.bin');
    expect(baseName('plain')).toBe('plain');
  });
});

describe('describePaths', () => {
  it('gives name and size, and zero size for a folder', async () => {
    const { api } = fakeApi();
    const out = await describePaths(api, ['C:\\Users\\a\\report.pdf', '/home/a/Photos']);
    expect(out).toEqual([
      { path: 'C:\\Users\\a\\report.pdf', name: 'report.pdf', size: 1234, isDirectory: false },
      { path: '/home/a/Photos', name: 'Photos', size: 0, isDirectory: true },
    ]);
  });

  it('skips a path that can no longer be read, and repeats', async () => {
    const { api } = fakeApi();
    const out = await describePaths(api, ['/gone', '/home/a/notes.txt', '/home/a/notes.txt']);
    expect(out.map((e) => e.name)).toEqual(['notes.txt']);
  });
});

describe('pickNativeFiles', () => {
  it('is null without the desktop app, so the browser picker stays in use', async () => {
    expect(await pickNativeFiles({}, null)).toBeNull();
    expect(hasNativeFiles()).toBe(false);
  });

  it('opens a multi-file picker and describes the choice', async () => {
    const { api } = fakeApi(['/home/a/notes.txt']);
    const out = await pickNativeFiles({}, api);
    expect(api.open).toHaveBeenCalledWith({ multiple: true, directory: false });
    expect(out).toEqual([
      { path: '/home/a/notes.txt', name: 'notes.txt', size: 5, isDirectory: false },
    ]);
  });

  it('can pick folders', async () => {
    const { api } = fakeApi(['/home/a/Photos']);
    await pickNativeFiles({ directory: true }, api);
    expect(api.open).toHaveBeenCalledWith({ multiple: true, directory: true });
  });

  it('returns an empty list when the person cancels', async () => {
    const { api } = fakeApi(null);
    expect(await pickNativeFiles({}, api)).toEqual([]);
    expect(api.stat).not.toHaveBeenCalled();
  });
});

describe('watchNativeDrops', () => {
  it('is null without the desktop app', async () => {
    expect(await watchNativeDrops({ drop: vi.fn() }, null)).toBeNull();
  });

  it('shows hover on enter and leave, and hands over described paths on drop', async () => {
    const { api, emit, unlisten } = fakeApi();
    const hover = vi.fn();
    const drop = vi.fn();
    const stop = await watchNativeDrops({ hover, drop }, api);
    emit({ type: 'enter', paths: ['/home/a/notes.txt'] });
    emit({ type: 'over' });
    expect(hover.mock.calls).toEqual([[true]]);
    emit({ type: 'leave' });
    expect(hover).toHaveBeenLastCalledWith(false);
    emit({ type: 'drop', paths: ['/home/a/notes.txt'] });
    await vi.waitFor(() => expect(drop).toHaveBeenCalledTimes(1));
    expect(drop).toHaveBeenCalledWith([
      { path: '/home/a/notes.txt', name: 'notes.txt', size: 5, isDirectory: false },
    ]);
    expect(hover).toHaveBeenLastCalledWith(false);
    stop?.();
    expect(unlisten).toHaveBeenCalled();
  });

  it('ignores a drop with no paths', async () => {
    const { api, emit } = fakeApi();
    const drop = vi.fn();
    await watchNativeDrops({ drop }, api);
    emit({ type: 'drop', paths: [] });
    await Promise.resolve();
    expect(drop).not.toHaveBeenCalled();
  });
});
