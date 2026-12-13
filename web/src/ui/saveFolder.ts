import { detailOf } from '../lib/debugInfo.ts';
import { FolderSaver } from '../lib/folderSave.ts';
import { saveFile, storedFile } from '../lib/storage.ts';
import { reasonFor, sayReason } from '../lib/transferErrors.ts';
import { canSaveFolder, pickSaveDir } from '../platform/saveFolder.ts';
import { addTransferError, clearTransferError, useBloop, type InboxItem } from '../store.ts';
import { current } from './hooks.ts';

/** The files of a received folder that are here whole and not saved yet. */
export const toSave = (items: InboxItem[]) =>
  items.filter((i) => i.file?.status === 'done' && i.file.store && !i.file.kept);

/**
 * "Save folder": every file that arrived, with its folders, into a folder the person picks (a new
 * `Photos (1)` if `Photos` is there, never writing over anything). A browser that can't save
 * folders saves the files one by one. Each saved file sends its "Saved" receipt.
 */
export async function saveReceivedFolder(name: string, items: InboxItem[]): Promise<void> {
  const id = `folder:${items[0]?.id}`;
  clearTransferError(id, 'save');
  const files = toSave(items);
  let saved = 0;
  try {
    if (!canSaveFolder()) {
      for (const i of files) {
        const f = i.file!;
        if ((await saveFile(await storedFile(f.store, f.name, f.mime))) === 'cancelled') return;
        current.mesh?.receiver.kept(i.id);
      }
      return;
    }
    const dir = await pickSaveDir();
    if (!dir) return;
    const saver = new FolderSaver(dir);
    for (const i of files) {
      const f = i.file!;
      await saver.save(f.folder!, f.name, await storedFile(f.store, f.name, f.mime));
      current.mesh?.receiver.kept(i.id);
      saved++;
    }
  } catch (e) {
    console.warn(`bloop: saved ${saved} of ${files.length} files of ${name}`, e);
    addTransferError({
      id,
      dir: 'save',
      name,
      reason: sayReason(reasonFor(e) === 'read' ? 'read' : reasonFor(e) === 'storage' ? 'storage' : 'other', 'save'),
      detail: detailOf(e, 'save'),
      // The files saved already are not saved twice.
      retry: () => {
        const ids = new Set(items.map((i) => i.id));
        void saveReceivedFolder(name, useBloop.getState().inbox.filter((i) => ids.has(i.id)));
      },
    });
  }
}
