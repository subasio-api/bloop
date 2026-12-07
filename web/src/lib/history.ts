import { patch, useBloop } from '../store.ts';
import { storage } from './storage.ts';

/**
 * Settings > Clear history: the Files feed, the chat, and every received file still held by the app.
 * Files that are arriving (or waiting for Accept) are left alone.
 */
export async function clearHistory() {
  const live = (status?: string) => status === 'receiving' || status === 'offered';
  const keep = useBloop.getState().inbox.filter((i) => live(i.file?.status));
  patch({ inbox: keep, chat: [], transferErrors: [], toast: undefined });
  const stores = new Set(keep.map((i) => i.file!.store));
  try {
    // Includes leftovers of earlier visits, which no list shows any more.
    const dir = (await navigator.storage.getDirectory()) as FileSystemDirectoryHandle & {
      keys(): AsyncIterable<string>;
    };
    const names: string[] = [];
    for await (const name of dir.keys()) if (!stores.has(name)) names.push(name);
    for (const name of names) await storage.remove(name);
  } catch (e) {
    console.warn('bloop: could not remove stored files', e);
  }
}
