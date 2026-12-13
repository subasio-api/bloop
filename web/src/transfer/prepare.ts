import { detailOf } from '../lib/debugInfo.ts';
import { hashFile } from '../lib/storage.ts';
import type { FileOffer } from '../lib/transfer.ts';
import { reasonFor, sayReason } from '../lib/transferErrors.ts';
import type { NativeTransfers } from '../platform/nativeTransfer.ts';
import { addTransferError, clearTransferError } from '../store.ts';
import { folderOf, hashNative, isHeldBack, isNative, type Outgoing } from './outgoing.ts';

/**
 * The offer for a picked file, once it is read and hashed; in a folder it carries its path and the
 * folder's `batch`. If it can't be read the error is shown with a Retry, and nothing is returned.
 */
export async function offerFor(
  file: Outgoing,
  native: NativeTransfers | null,
  batch: string | undefined,
  retry: () => void,
): Promise<FileOffer | undefined> {
  let hash: string;
  try {
    hash = await (isNative(file) ? hashNative(file, native) : hashFile(file));
  } catch (e) {
    const id = crypto.randomUUID();
    const why = reasonFor(e);
    addTransferError({
      id,
      dir: 'send',
      name: file.name,
      reason: sayReason(why === 'other' ? 'read' : why, 'send'),
      detail: detailOf(e, 'hash', file),
      retry: () => {
        clearTransferError(id, 'send');
        retry();
      },
    });
    return undefined;
  }
  const offer: FileOffer = {
    t: 'file',
    id: crypto.randomUUID(),
    name: file.name,
    size: file.size,
    mime: file.type,
    hash,
  };
  const path = folderOf(file);
  const held = isHeldBack(file) ? ({ hold: true } as const) : {};
  return path ? { ...offer, ...held, path, batch } : { ...offer, ...held };
}
