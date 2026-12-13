import { folderParts, numbered } from './relPath.ts';
import { safeFileName } from './transfer.ts';

/** A folder the person chose to save into: the browser's folder handle, the app's path, or memory in tests. */
export interface SaveDir {
  /** True if something with this name is in the folder already. */
  has(name: string): Promise<boolean>;
  /** The folder `name` inside this one, made if it isn't there. */
  folder(name: string): Promise<SaveDir>;
  /** Writes a new file `name` (never one that is there: callers check with `has`). */
  write(name: string, file: Blob): Promise<void>;
}

/** Most numbered names tried, as `MAX_TRIES` in `net/src/placement.rs`. */
const MAX_TRIES = 10_000;

/**
 * Saves the files of received folders inside a chosen folder, as `net/src/placement.rs` does for
 * the app: each top-level folder becomes a new folder (`Photos (1)` when `Photos` is there), so a
 * save never mixes into what was there, and no file is ever written over (`a (1).txt`). Names are
 * cleaned for this file system; a path that isn't safe is refused. Save one file at a time.
 */
export class FolderSaver {
  /** Each folder made so far, by its cleaned path as sent; the top one may have got a number. */
  private made = new Map<string, { dir: SaveDir; path: string }>();

  constructor(private readonly root: SaveDir) {}

  /** Saves one file at `folder` (a path as sent); returns where it went, relative to the chosen folder. */
  async save(folder: string, name: string, file: Blob): Promise<string> {
    const parts = folderParts(folder);
    if (!parts) throw new Error('unsafe folder path');
    const at = await this.dir(parts.map(safeFileName));
    const free = await freeName(at.dir, safeFileName(name), true);
    await at.dir.write(free, file);
    return `${at.path}/${free}`;
  }

  /** The folder for these cleaned names, made once per save. */
  private async dir(names: string[]): Promise<{ dir: SaveDir; path: string }> {
    const key = names.join('/');
    const known = this.made.get(key);
    if (known) return known;
    let made: { dir: SaveDir; path: string };
    if (names.length === 1) {
      const top = await freeName(this.root, names[0], false);
      made = { dir: await this.root.folder(top), path: top };
    } else {
      const up = await this.dir(names.slice(0, -1));
      const last = names[names.length - 1];
      made = { dir: await up.dir.folder(last), path: `${up.path}/${last}` };
    }
    this.made.set(key, made);
    return made;
  }
}

/** The first of `name`, `name (1)`, … that isn't taken in `dir`. */
async function freeName(dir: SaveDir, name: string, keepExtension: boolean): Promise<string> {
  for (let n = 0; n < MAX_TRIES; n++) {
    const candidate = numbered(name, n, keepExtension);
    if (!(await dir.has(candidate))) return candidate;
  }
  throw new Error(`no free name for ${name}`);
}
