import { b64, unb64 } from './crypto.ts';
import { fromUrl, toUrl, type Relay } from './offline.ts';

/**
 * Offline pairing's text payload: the handshake messages packed into one scannable string. Loaded
 * only when offline pairing is used.
 */

const KINDS = ['pake', 'hello', 'sdp', 'ice', 'card'] as const;
const PREFIX = 'bloop1:';
const Z = 0x80;

/** Packs messages into one string: `bloop1:` then base64url of [kind|flags, length, bytes]... */
export function encodeBundle(msgs: Relay[]): string {
  const parts: number[] = [];
  for (const m of msgs) {
    const body =
      m.k === 'pake' ? unb64(m.m) : Uint8Array.from([...unb64(m.box.iv), ...unb64(m.box.ct)]);
    parts.push(KINDS.indexOf(m.k) | (m.k !== 'pake' && m.z ? Z : 0));
    for (let n = body.length; ; n >>= 7) {
      parts.push((n & 0x7f) | (n > 0x7f ? 0x80 : 0));
      if (n <= 0x7f) break;
    }
    for (const b of body) parts.push(b);
  }
  return PREFIX + toUrl(b64(Uint8Array.from(parts)));
}

/** Throws on anything that isn't a well-formed bundle. */
export function decodeBundle(text: string): Relay[] {
  const t = text.trim();
  if (!t.startsWith(PREFIX)) throw new Error('not a Bloop pairing code');
  let bytes: Uint8Array;
  try {
    bytes = unb64(fromUrl(t.slice(PREFIX.length)));
  } catch {
    throw new Error('not a Bloop pairing code');
  }
  const out: Relay[] = [];
  for (let i = 0; i < bytes.length;) {
    const k = KINDS[bytes[i] & 0x0f];
    const z = bytes[i] & Z ? (1 as const) : undefined;
    i++;
    let len = 0;
    for (let shift = 0; ; shift += 7) {
      if (i >= bytes.length || shift > 21) throw new Error('truncated pairing code');
      const b = bytes[i++];
      len |= (b & 0x7f) << shift;
      if (!(b & 0x80)) break;
    }
    if (!k || i + len > bytes.length) throw new Error('truncated pairing code');
    const body = bytes.slice(i, i + len);
    i += len;
    if (k === 'pake') out.push({ k, m: b64(body) });
    else if (body.length < 12) throw new Error('truncated pairing code');
    else out.push({ k, box: { iv: b64(body.slice(0, 12)), ct: b64(body.slice(12)) }, z });
  }
  return out;
}
