/**
 * Small files kept in memory instead of on disk. Opening, closing and deleting a file in the
 * browser's file system costs about 0.8 s in Firefox (0.01 s in Chromium), however small the file
 * is, so a hundred small files took over a minute. A small file is a few megabytes at most and
 * lives only until it is saved or removed, so it is held in memory, up to a total; whatever does
 * not fit goes to disk as before.
 */
import type { Backend } from './backend.ts';

/** The biggest file held in memory. */
export const MAX_SMALL_FILE = 8 * 1024 * 1024;
/** All small files held in memory together, so many of them can't fill it. */
export const MAX_SMALL_TOTAL = 64 * 1024 * 1024;

export interface SmallLimits {
  file: number;
  total: number;
}

export interface Storing extends Backend {
  /** A file of `size` bytes is about to arrive under `name`: say where it will be kept. */
  expect(name: string, size: number): void;
}

/**
 * `disk` for everything but the small files `expect` picks, which go to `memory`. A file stays
 * where it started: asking again for one already kept (a resumed transfer) changes nothing.
 */
export function withSmallFiles(
  disk: Backend,
  memory: Backend,
  limits: SmallLimits = { file: MAX_SMALL_FILE, total: MAX_SMALL_TOTAL },
): Storing {
  /** What each small file may take, by name. */
  const held = new Map<string, number>();
  let total = 0;
  /** Files already begun on disk (a transfer that carries on): they stay there. */
  const begun = new Set<string>();
  const of = (name: string) => {
    if (held.has(name)) return memory;
    begun.add(name);
    return disk;
  };

  return {
    kind: disk.kind,
    expect(name, size) {
      if (disk.kind === 'memory' || held.has(name) || begun.has(name)) return;
      if (size > limits.file || total + size > limits.total) return;
      held.set(name, size);
      total += size;
    },
    size: (name) => of(name).size(name),
    write: (name, offset, bytes) => of(name).write(name, offset, bytes),
    file: (name) => of(name).file(name),
    async remove(name) {
      const room = held.get(name);
      if (room === undefined) {
        begun.delete(name);
        return disk.remove(name);
      }
      held.delete(name);
      total -= room;
      await memory.remove(name);
    },
    names: async () => [...new Set([...(await disk.names()), ...(await memory.names())])],
  };
}
