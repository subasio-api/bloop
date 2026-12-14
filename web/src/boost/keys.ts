/**
 * LAN Boost's keys from the 128-bit secret in the link's `#` fragment, which the browser never
 * sends anywhere. HKDF-SHA256 in plain JS (`@noble/hashes`): the Boost page is served over plain
 * `http://` on the computer's Nearby network, where `crypto.subtle` doesn't exist. The same
 * derivation runs in the desktop app (`desktop/src-tauri/src/native/boost/keys.rs`); both test the
 * same vector.
 */
import { hkdf } from '@noble/hashes/hkdf.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex } from '@noble/hashes/utils.js';

export const SECRET_LEN = 16;
export const TRANSFER_ID_LEN = 16;
const text = new TextEncoder();
const TOKEN_INFO = text.encode('bloop boost v1 token');
const TRANSFER_INFO = text.encode('bloop boost v1 transfer');

/** The secret in a link's fragment (base64url, 22 characters), or null if it isn't one. */
export function parseSecret(fragment: string): Uint8Array | null {
  const s = fragment.replace(/^#/, '');
  if (!/^[A-Za-z0-9_-]{22}$/.test(s)) return null;
  const binary = atob(s.replace(/-/g, '+').replace(/_/g, '/') + '==');
  return Uint8Array.from(binary, (c) => c.charCodeAt(0));
}

/** What every API request carries (64 hex digits). */
export const boostToken = (secret: Uint8Array): string =>
  bytesToHex(hkdf(sha256, secret, undefined, TOKEN_INFO, 32));

/** The file-layer key of transfer `id`. */
export function transferKey(secret: Uint8Array, id: Uint8Array): Uint8Array {
  const info = new Uint8Array(TRANSFER_INFO.length + id.length);
  info.set(TRANSFER_INFO);
  info.set(id, TRANSFER_INFO.length);
  return hkdf(sha256, secret, undefined, info, 32);
}

/** A new random transfer id, from `crypto.getRandomValues` (there on insecure pages too). */
export function randomTransferId(): Uint8Array {
  return crypto.getRandomValues(new Uint8Array(TRANSFER_ID_LEN));
}
