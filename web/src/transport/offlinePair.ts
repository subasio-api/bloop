import type { Roster } from './roster.ts';

/** The only peer an offline pairing ever has. */
export const OFFLINE_PEER = 'offline';

/** Offline: the next payload to show the other device (empty if nothing is waiting). */
export async function offlineNext(peers: Roster): Promise<string> {
  const out = (await peers.get(OFFLINE_PEER)?.takeOut()) ?? [];
  if (!out.length) return '';
  const { encodeBundle } = await import('../lib/bundle.ts');
  return encodeBundle(out);
}

/** Offline: handles a payload scanned or pasted from the other device. Throws if it isn't one. */
export async function offlineAccept(peers: Roster, text: string): Promise<string> {
  const { decodeBundle } = await import('../lib/bundle.ts');
  const msgs = decodeBundle(text);
  if (!msgs.length) throw new Error('empty pairing code');
  let p = peers.get(OFFLINE_PEER) ?? peers.connect(OFFLINE_PEER);
  // A fresh first message on a finished peer means the other side started over.
  if (msgs[0].k === 'pake' && p.pakeDone) p = peers.connect(OFFLINE_PEER);
  for (const m of msgs) p.handle(m);
  return offlineNext(peers);
}
