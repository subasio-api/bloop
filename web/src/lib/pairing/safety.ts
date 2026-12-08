import { sha512 } from '@noble/hashes/sha2.js';
import { compareBytes } from './exchange.ts';

/**
 * The 6-digit safety number both screens show after pairing (port of `net/src/safety.rs`; read its
 * header for why it is safe enough). It comes from the two identity keys alone, in either order.
 */
const CONTEXT = new TextEncoder().encode('bloop/safety-number/v1');
/** Rounds of SHA-512 per number (Signal's fingerprint uses the same count). */
const ROUNDS = 5200;

/** The six digits, with leading zeros. */
export function safetyNumber(a: Uint8Array, b: Uint8Array): string {
  const [low, high] = compareBytes(a, b) < 0 ? [a, b] : [b, a];
  let digest = sha512.create().update(CONTEXT).update(low).update(high).digest();
  for (let i = 1; i < ROUNDS; i++)
    digest = sha512.create().update(digest).update(low).update(high).digest();
  const first = new DataView(digest.buffer, digest.byteOffset, 8).getBigUint64(0);
  return String(first % 1_000_000n).padStart(6, '0');
}

/** Two groups of three, the way a person reads it out: `042 917`. */
export const showSafetyNumber = (digits: string) => `${digits.slice(0, 3)} ${digits.slice(3)}`;
