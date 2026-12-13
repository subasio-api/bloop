import * as Comlink from 'comlink';
import type { StorageApi } from './storage.worker.ts';
import { isTauri, saveFileNative } from '../platform/desktop.ts';
import { deviceKind, isIOS } from '../platform/device.ts';
import { canShareFile, savePicker } from '../platform/save.ts';
import { blocks, safeFileName, type Sink } from './transfer.ts';
import { chooseSaveMethod, trySave, type SaveMethod } from './saveMethod.ts';

export const storage = Comlink.wrap<StorageApi>(
  new Worker(new URL('./storage.worker.ts', import.meta.url), { type: 'module' }),
);

/** Takes chunks as they come off the wire: the worker decrypts each one as it stores it. */
export const sealedStorage: Sink = {
  size: (name) => storage.size(name),
  write: (name, offset, frame, most) =>
    // An empty file has no chunks, so nothing to decrypt: the empty write just creates it.
    frame.length
      ? storage.writeSealed(name, offset, Comlink.transfer(frame, [frame.buffer]), most ?? Infinity)
      : storage.write(name, offset, frame),
  hash: (name) => storage.hash(name),
  remove: (name) => storage.remove(name),
};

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

/** A received file, still backed by the browser's storage rather than loaded into memory. */
export async function storedFile(store: string, name: string, type: string): Promise<File> {
  return new File([await storage.file(store)], name, { type });
}

export async function forget(store: string) {
  await storage.remove(store);
}

/**
 * Chrome/Edge: save to a chosen folder. iOS: the share sheet. Others, or if those fail: a download.
 * Says how it was saved, or "cancelled" if the person closed the dialog or sheet.
 */
export async function saveFile(file: File): Promise<SaveMethod | 'cancelled'> {
  const picker = savePicker();
  const order = chooseSaveMethod({
    tauri: isTauri(),
    picker: !!picker,
    ios: isIOS(deviceKind()),
    canShare: canShareFile(file),
  });
  return trySave(order, {
    // The name is the sender's: cleaned, so it can't name a folder for the dialog to open.
    native: async () => {
      if (!(await saveFileNative(file, safeFileName(file.name))))
        throw new DOMException('The save dialog was closed', 'AbortError');
    },
    picker: async () => {
      const handle = await picker!({ suggestedName: safeFileName(file.name) });
      const w = await (
        handle as unknown as { createWritable(): Promise<WritableStream> }
      ).createWritable();
      await file.stream().pipeTo(w);
    },
    share: () => navigator.share({ files: [file] }),
    download: async () => download(file),
  });
}

function download(file: File) {
  const a = document.createElement('a');
  a.href = URL.createObjectURL(file);
  a.download = safeFileName(file.name);
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
}
