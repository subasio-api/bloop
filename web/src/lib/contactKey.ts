import { ed25519, x25519 } from '@noble/curves/ed25519.js';
import { hkdf } from '@noble/hashes/hkdf.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex, hexToBytes, utf8ToBytes } from '@noble/hashes/utils.js';

const LABEL = utf8ToBytes('bloop contact secret v1');

/**
 * The secret a contact saved from a room shares with you, standing in for a pairing secret: X25519 of your
 * identity key and theirs (both proven in the room's handshake), bound to both keys. Both devices get the
 * same 32 bytes without sending anything, nobody else can, and every pair gets a different one.
 * Throws for your own key, a malformed key, or a key that would give an all-zero agreement.
 */
export function contactSecret(mySecret: Uint8Array, theirKey: string): Uint8Array {
  const mine = ed25519.getPublicKey(mySecret);
  const theirs = hexToBytes(theirKey);
  if (theirs.length !== 32 || !ed25519.utils.isValidPublicKey(theirs))
    throw new Error('not an identity key');
  if (bytesToHex(mine) === bytesToHex(theirs)) throw new Error('that is this device');
  // x25519 refuses (throws on) an all-zero result, so a low-order key can't force a known secret.
  const shared = x25519.getSharedSecret(
    ed25519.utils.toMontgomerySecret(mySecret),
    ed25519.utils.toMontgomery(theirs),
  );
  // Sorted, so both sides feed the same order.
  const [lo, hi] = [mine, theirs].sort((x, y) => (bytesToHex(x) < bytesToHex(y) ? -1 : 1));
  const info = new Uint8Array(64);
  info.set(lo, 0);
  info.set(hi, 32);
  return hkdf(sha256, shared, LABEL, info, 32);
}
