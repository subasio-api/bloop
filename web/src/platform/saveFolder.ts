import type { SaveDir } from '../lib/folderSave.ts';
import { isTauri } from './desktop.ts';

/** The browser's folder handle, as much of it as saving needs (Chromium's File System Access API). */
interface DirHandle {
  getFileHandle(name: string, o?: { create?: boolean }): Promise<{ createWritable(): Promise<WritableStream> }>;
  getDirectoryHandle(name: string, o?: { create?: boolean }): Promise<DirHandle>;
}

type DirPicker = (o: { mode: 'readwrite'; id?: string }) => Promise<DirHandle>;

const dirPicker = (): DirPicker | undefined =>
  (window as unknown as { showDirectoryPicker?: DirPicker }).showDirectoryPicker;

/** True if this browser or the app can save a folder with its folders inside (not one file at a time). */
export const canSaveFolder = (): boolean => isTauri() || !!dirPicker();

/**
 * Asks the person where to save a folder: the app's folder dialog, or the browser's folder picker.
 * Null if they closed it, or if this browser can't save folders at all.
 */
export async function pickSaveDir(): Promise<SaveDir | null> {
  if (isTauri()) return pickAppDir();
  const pick = dirPicker();
  if (!pick) return null;
  try {
    return handleDir(await pick({ mode: 'readwrite', id: 'bloop-save' }));
  } catch (e) {
    if ((e as Error)?.name === 'AbortError') return null;
    throw e;
  }
}

function handleDir(h: DirHandle): SaveDir {
  return {
    has: async (name) => {
      try {
        await h.getFileHandle(name);
        return true;
      } catch (e) {
        const why = (e as Error)?.name;
        // A folder by that name is taken too.
        if (why === 'TypeMismatchError') return true;
        if (why === 'NotFoundError') return false;
        throw e;
      }
    },
    folder: async (name) => handleDir(await h.getDirectoryHandle(name, { create: true })),
    write: async (name, file) => {
      const out = await (await h.getFileHandle(name, { create: true })).createWritable();
      await file.stream().pipeTo(out);
    },
  };
}

/** The app: a folder dialog. Only the chosen folder (and what is inside it) may be written. */
async function pickAppDir(): Promise<SaveDir | null> {
  const { open } = await import('@tauri-apps/plugin-dialog');
  const root = await open({ directory: true, recursive: true });
  return typeof root === 'string' ? appDir(root) : null;
}

function appDir(path: string): SaveDir {
  const at = async (name: string) => (await import('@tauri-apps/api/path')).join(path, name);
  return {
    has: async (name) => (await import('@tauri-apps/plugin-fs')).exists(await at(name)),
    folder: async (name) => {
      const inside = await at(name);
      await (await import('@tauri-apps/plugin-fs')).mkdir(inside, { recursive: true });
      return appDir(inside);
    },
    write: async (name, file) => {
      const fs = await import('@tauri-apps/plugin-fs');
      // `createNew`: fails rather than write over a file that appeared meanwhile.
      const out = await fs.open(await at(name), { write: true, createNew: true });
      try {
        const reader = file.stream().getReader();
        for (;;) {
          const { done, value } = await reader.read();
          if (done) break;
          await out.write(value);
        }
      } finally {
        await out.close();
      }
    },
  };
}
