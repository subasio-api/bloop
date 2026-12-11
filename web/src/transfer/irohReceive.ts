import { celebrate } from '../lib/confetti.ts';
import { contactFor } from '../lib/contactSync.ts';
import { bloop } from '../lib/sound.ts';
import { displayName, type FileOffer } from '../lib/transfer.ts';
import type { NativeTransfers } from '../platform/nativeTransfer.ts';
import { alertMe } from '../room/alert.ts';
import { patch, updateInbox } from '../store.ts';
import type { Peer } from '../transport/peer.ts';
import { receiveIroh } from './iroh.ts';

/**
 * Receiver, app to app: the accepted file is fetched over iroh straight into Downloads. Progress
 * and the final "ok" go back through the room's encrypted channel as for any file. `started`
 * gets the app's id for the receive (to pause or cancel it). Resolves "old way" if it should be
 * taken the old way instead (nothing is shown as an error).
 */
export async function takeViaIroh(
  api: NativeTransfers,
  m: FileOffer & { ticket: string },
  from: string,
  peerFor: (key: string) => Peer | undefined,
  started: (id: string) => void,
): Promise<'saved' | 'cancelled' | 'old way'> {
  const file = {
    name: displayName(m.name),
    size: m.size,
    mime: m.mime,
    store: '',
    received: 0,
    status: 'receiving' as const,
    native: true,
  };
  patch((s) =>
    s.inbox.some((i) => i.id === m.id)
      ? { inbox: s.inbox.map((i) => (i.id === m.id ? { ...i, file } : i)) }
      : { inbox: [{ id: m.id, from, at: Date.now(), file }, ...s.inbox] },
  );
  const result = await receiveIroh(api, m.ticket, {
    progress: (bytes) => {
      // The connection to the sender may have been replaced meanwhile: whoever is there now hears it.
      peerFor(from)?.send({ t: 'prog', id: m.id, bytes });
      updateInbox(m.id, (i) => (i.file ? { ...i, file: { ...i.file, received: bytes } } : i));
    },
    started,
    contact: contactFor(from),
  });
  if ('fallback' in result) {
    console.info(`bloop: ${m.name} goes the old way: ${result.fallback}`);
    return 'old way';
  }
  // Cancelled here (the inbox item is gone already) or by the sender: nothing is left of it.
  if ('cancelled' in result) {
    patch((s) => ({ inbox: s.inbox.filter((i) => i.id !== m.id) }));
    return 'cancelled';
  }
  peerFor(from)?.send({ t: 'ok', id: m.id });
  updateInbox(m.id, (i) => ({
    ...i,
    file: { ...i.file!, received: m.size, status: 'done', saved: result.saved[0] },
  }));
  bloop('file');
  celebrate();
  const p = peerFor(from);
  if (p?.device) alertMe('file', p.device, displayName(m.name));
  return 'saved';
}
