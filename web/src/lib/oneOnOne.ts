import type { RoomCode } from '@bloop/shared';
import { hkdf } from '@noble/hashes/hkdf.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex, utf8ToBytes } from '@noble/hashes/utils.js';

const LABEL = 'bloop/one-on-one/v1';

/**
 * The private room two contacts meet in for a 1-on-1, with no code to share: made from the secret only they
 * know (pairing, or both identity keys) and both keys, so both devices get the same room and nobody else can.
 * The number is all the Worker sees (it spreads pairs over 1000 to 9999); the password is 256 bits, so the
 * room's Nostr topic and key can't be guessed the way a two-word code's can. Keys are identity keys in hex.
 */
export function oneOnOneCode(pairSecret: Uint8Array, a: string, b: string): RoomCode {
  if (a === b) throw new Error('a 1-on-1 needs two devices');
  const [lo, hi] = [a, b].sort();
  const bytes = hkdf(sha256, pairSecret, undefined, utf8ToBytes(`${LABEL}/${lo}/${hi}`), 34);
  return {
    nameplate: String(1000 + (((bytes[0] << 8) | bytes[1]) % 9000)),
    password: bytesToHex(bytes.subarray(2)),
  };
}
