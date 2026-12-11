import { patch, useBloop } from '../store.ts';
import type { Peer } from '../transport/peer.ts';
import { checkKeyChange, keepVerifiedName } from './keys.ts';

/** What the room records when a device's handshake is done: who it is, and the host's look for it. */
export function noteArrival(p: Peer, isHere: (key: string) => boolean) {
  checkKeyChange(p.device!, isHere);
  keepVerifiedName(p.device!);
  const key = p.device!.key;
  patch((s) => ({
    joined: [...s.joined.filter((k) => k !== key), key],
    known: { ...s.known, [key]: p.device! },
  }));
}

/** The host's look reaches whoever just arrived (or came back) over the encrypted channel. */
export function shareLook(p: Peer) {
  const s = useBloop.getState();
  if (s.host && !s.keyChanged[p.device!.key]) p.send({ t: 'decor', d: s.decor });
}
