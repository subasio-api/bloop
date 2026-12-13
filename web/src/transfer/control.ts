import type { Ctrl } from '../transport/ctrl.ts';
import type { Peer } from '../transport/peer.ts';
import type { Receiver } from './receiver.ts';
import type { Sender } from './sender.ts';

/**
 * A file transfer's control message from a device that is let in and trusted: offers, answers,
 * progress, pause, abort, retry, renames and receipts. False if it isn't one of these.
 */
export async function onTransferMsg(
  p: Peer,
  m: Ctrl,
  sender: Sender,
  receiver: Receiver,
): Promise<boolean> {
  const from = p.device!.key;
  switch (m.t) {
    case 'file':
      // Not awaited: taking a file waits on storage, and the messages behind it must not.
      receiver.offerInBackground(p, m);
      break;
    case 'retry':
      if (!sender.resend(from, m.id)) p.send({ t: 'nojob', id: m.id });
      break;
    case 'abort':
      // After the offer it cancels, which may still be on its way in.
      await receiver.settled(m.id);
      receiver.aborted(p, m.id);
      break;
    case 'pause':
      if (m.on) p.waits.paused.add(m.id);
      else p.waits.paused.delete(m.id);
      break;
    case 'nojob':
      receiver.noJob(from, m.id);
      break;
    case 'prog':
      sender.progress(from, m.id, m.bytes);
      break;
    case 'accept':
      p.waits.resolve(m.id, 'accept', m);
      break;
    case 'rename':
      await receiver.settled(m.id);
      receiver.renamed(from, m.id, m.name);
      break;
    case 'saved':
      sender.receipt(from, m.id);
      break;
    case 'ok':
    case 'bad':
      p.waits.resolve(m.id, 'result', m);
      break;
    default:
      return false;
  }
  return true;
}
