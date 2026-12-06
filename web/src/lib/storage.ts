import * as Comlink from 'comlink';
import type { StorageApi } from './storage.worker.ts';
import { deviceKind, isIOS } from './env.ts';
import { isTauri, saveFileNative } from './desktop.ts';
import { blocks, safeFileName } from './transfer.ts';
import { chooseSaveMethod } from './saveMethod.ts';

export const storage = Comlink.wrap<StorageApi>(
  new Worker(new URL('./storage.worker.ts', import.meta.url), { type: 'module' }),
);

/** BLAKE3 of a picked file. The main thread reads it as a stream; only plain bytes go to the worker. */
export async function hashFile(file: Blob): Promise<string> {
  const id = crypto.randomUUID();
  await storage.hashStart(id);
  try {
    for await (const b of blocks(file)) {
      const copy = b.slice();
      await storage.hashPart(id, Comlink.transfer(copy, [copy.buffer]));
    }
  } catch (e) {
    await storage.hashAbort(id).catch(() => {});
    throw e;
  }
  return storage.hashEnd(id);
}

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
  const picker = (window as unknown as { showSaveFilePicker?: SavePicker }).showSaveFilePicker;
  const order = chooseSaveMethod({
    tauri: isTauri(),
    picker: !!picker,
    ios: isIOS(deviceKind()),
    canShare: !!navigator.canShare?.({ files: [file] }),
  });
  if (order.includes('native')) {
    try {
      await saveFileNative(file);
      return;
    } catch {
      /* fall through to a normal download */
    }
  }
  if (picker && order.includes('picker')) {
    try {
      const handle = await picker({ suggestedName: safeFileName(file.name) });
      const w = await (
        handle as unknown as { createWritable(): Promise<WritableStream> }
      ).createWritable();
      await file.stream().pipeTo(w);
      return;
    } catch (e) {
      if ((e as Error).name === 'AbortError') return;
    }
  }
  if (order.includes('share')) {
    await navigator.share({ files: [file] }).catch(() => {});
    return;
  }
  const a = document.createElement('a');
  a.href = URL.createObjectURL(file);
  a.download = safeFileName(file.name);
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
}
