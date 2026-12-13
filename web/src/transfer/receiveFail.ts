import { detailOf, type Step } from '../lib/debugInfo.ts';
import { storage } from '../lib/storage.ts';
import type { FileOffer } from '../lib/transfer.ts';
import { sayReason, type FailReason } from '../lib/transferErrors.ts';
import { addTransferError, clearTransferError, updateInbox } from '../store.ts';
import type { Peer } from '../transport/peer.ts';

/** The connected device with this key that we may talk to, if any. */
type PeerFor = (key: string) => Peer | undefined;

/** The receiver's own Retry: ask the sender to offer the file again. */
export function retryReceive(peerFor: PeerFor, key: string, id: string, name: string) {
  const p = peerFor(key);
  if (!p) {
    addTransferError({
      id,
      dir: 'receive',
      name,
      reason: 'that device isn’t connected any more. Ask them to send it again',
      retry: () => retryReceive(peerFor, key, id, name),
    });
    return;
  }
  clearTransferError(id, 'receive');
  updateInbox(id, (i) => ({ ...i, file: { ...i.file!, received: 0, status: 'receiving' } }));
  p.send({ t: 'retry', id });
}

/** Our Retry reached a sender that no longer has the file `name`. */
export function senderLostIt(peerFor: PeerFor, from: string, id: string, name: string) {
  updateInbox(id, (i) => ({ ...i, file: { ...i.file!, status: 'bad' } }));
  addTransferError({
    id,
    dir: 'receive',
    name,
    reason: 'that device no longer has the file. Ask them to send it again',
    retry: () => retryReceive(peerFor, from, id, name),
  });
}

/** An incoming file failed here: drop what arrived, tell the sender why, and show it with a Retry. */
export function receiveFailed(
  peerFor: PeerFor,
  p: Peer,
  offer: FileOffer,
  store: string,
  reason: FailReason,
  cause?: unknown,
  step: Step = 'write',
) {
  p.inbound.drop(offer.id);
  void storage.remove(store).catch(() => {});
  p.send({ t: 'bad', id: offer.id, reason });
  const key = p.device?.key;
  updateInbox(offer.id, (i) => (i.file ? { ...i, file: { ...i.file, status: 'bad' } } : i));
  addTransferError({
    id: offer.id,
    dir: 'receive',
    name: offer.name,
    reason: sayReason(reason, 'receive'),
    detail: detailOf(cause ?? new Error(`transfer failed: ${reason}`), step, {
      size: offer.size,
      type: offer.mime,
    }),
    retry: () => key && retryReceive(peerFor, key, offer.id, offer.name),
  });
}
