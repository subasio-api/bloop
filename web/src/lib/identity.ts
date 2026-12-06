import { ed25519 } from '@noble/curves/ed25519.js';
import { bytesToHex, hexToBytes } from '@noble/hashes/utils.js';
import { get, set } from 'idb-keyval';

export interface Identity {
  secret: Uint8Array;
  /** Hex public key: the device's stable id, used to remember renames and merges. */
  key: string;
}

let cached: Promise<Identity> | undefined;

/** Made once per browser profile and kept in IndexedDB. */
export function identity(): Promise<Identity> {
  return (cached ??= (async () => {
    let secret = await get<Uint8Array>('device-secret');
    if (!secret) {
      secret = ed25519.utils.randomSecretKey();
      await set('device-secret', secret);
    }
    return { secret, key: bytesToHex(ed25519.getPublicKey(secret)) };
  })());
}

export const sign = (msg: Uint8Array, secret: Uint8Array) => ed25519.sign(msg, secret);

export function verify(sig: Uint8Array, msg: Uint8Array, keyHex: string): boolean {
  try {
    return ed25519.verify(sig, msg, hexToBytes(keyHex));
  } catch {
    return false;
  }
}
