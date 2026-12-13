import { patch, useBloop } from '../store.ts';
import { storage } from './storage.ts';
import { clearTransferHistory } from './transferHistory.ts';
import { COPY_PREFIX } from '../transfer/outbox.ts';

/**
 * Settings > Clear history: the Files feed, the chat, and every received file still held by the app.
 * Files that are arriving (or waiting for Accept) are left alone.
 */
export async function clearHistory() {
  const live = (status?: string) => status === 'receiving' || status === 'offered';
  const keep = useBloop.getState().inbox.filter((i) => live(i.file?.status));
  patch({ inbox: keep, chat: [], transferErrors: [], toast: undefined });
  await clearTransferHistory();
  const stores = new Set(keep.map((i) => i.file!.store));
  try {
    // Includes leftovers of earlier visits, which no list shows any more. Files waiting to be sent stay.
    for (const name of await storage.names())
      if (!stores.has(name) && !name.startsWith(COPY_PREFIX)) await storage.remove(name);
  } catch (e) {
    console.warn('bloop: could not remove stored files', e);
  }
}
