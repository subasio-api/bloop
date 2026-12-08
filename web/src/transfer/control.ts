import type { Ctrl } from '../transport/ctrl.ts';
import type { Peer } from '../transport/peer.ts';
import type { Receiver } from './receiver.ts';
import type { Sender } from './sender.ts';

/**
 * A file transfer's control message from a device that is let in and trusted: offers, answers,
 * progress, pause, abort and retry. False if it isn't one of these.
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
      await receiver.offer(p, m);
      break;
    case 'retry':
      if (!sender.resend(from, m.id)) p.send({ t: 'nojob', id: m.id });
      break;
    case 'abort':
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
    case 'ok':
    case 'bad':
      p.waits.resolve(m.id, 'result', m);
      break;
    default:
      return false;
  }
  return true;
}
