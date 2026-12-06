import * as Comlink from 'comlink';
import type { StorageApi } from './storage.worker.ts';
import { deviceKind, isIOS } from './env.ts';
import { isTauri, saveFileNative } from './desktop.ts';

export const storage = Comlink.wrap<StorageApi>(
  new Worker(new URL('./storage.worker.ts', import.meta.url), { type: 'module' }),
);

/** A received file, read straight from OPFS (disk-backed, not loaded into memory). */
export async function storedFile(store: string, name: string, type: string): Promise<File> {
  const f = await (await (await navigator.storage.getDirectory()).getFileHandle(store)).getFile();
  return new File([f], name, { type });
}

export async function forget(store: string) {
  await storage.remove(store);
}

type SavePicker = (o: { suggestedName: string }) => Promise<FileSystemFileHandle>;

/** Chrome/Edge: save to a chosen folder. iOS: the share sheet. Others: a normal download. */
export async function saveFile(file: File) {
  if (isTauri()) {
    try {
      await saveFileNative(file);
      return;
    } catch {
      /* fall through to a normal download */
    }
  }
  const picker = (window as unknown as { showSaveFilePicker?: SavePicker }).showSaveFilePicker;
  if (picker) {
    try {
      const handle = await picker({ suggestedName: file.name });
      const w = await (
        handle as unknown as { createWritable(): Promise<WritableStream> }
      ).createWritable();
      await file.stream().pipeTo(w);
      return;
    } catch (e) {
      if ((e as Error).name === 'AbortError') return;
    }
  }
  if (isIOS(deviceKind()) && navigator.canShare?.({ files: [file] })) {
    await navigator.share({ files: [file] }).catch(() => {});
    return;
  }
  const a = document.createElement('a');
  a.href = URL.createObjectURL(file);
  a.download = file.name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
}
