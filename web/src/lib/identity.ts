import { ed25519 } from '@noble/curves/ed25519.js';
import { bytesToHex, hexToBytes } from '@noble/hashes/utils.js';
import { get, set } from 'idb-keyval';

export interface Identity {
  secret: Uint8Array;
  /** Hex public key: the device's stable id, used to remember renames and merges. */
  key: string;
  /** Another tab holds this profile's stored identity, so this one is for this session only. */
  throwaway?: boolean;
}

const LOCK = 'bloop-device-identity';
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/**
 * Only one tab of a browser profile may use the stored identity. Windows and tabs of one profile
 * (an incognito session included) share IndexedDB, so without this they would all be the same device.
 * The lock is held until the tab closes. A reload gets a few short retries while the old page lets go.
 */
async function claimStoredIdentity(): Promise<boolean> {
  if (!navigator.locks) return true; // can't tell: keep the old one-identity-per-profile behaviour
  for (let attempt = 0; attempt < 4; attempt++) {
    const got = await new Promise<boolean>((resolve) => {
      void navigator.locks.request(LOCK, { ifAvailable: true }, (lock) => {
        resolve(lock !== null);
        return lock ? new Promise<never>(() => {}) : undefined;
      });
    });
    if (got) return true;
    await sleep(200);
  }
  return false;
}

let cached: Promise<Identity> | undefined;

const fromSecret = (secret: Uint8Array): Identity => ({
  secret,
  key: bytesToHex(ed25519.getPublicKey(secret)),
});

/**
 * The first tab in a browser profile gets the identity kept in IndexedDB. Any other tab of the same
 * profile gets its own throwaway identity for this session, so it behaves as a separate device.
 */
export function identity(): Promise<Identity> {
  return (cached ??= (async () => {
    if (!(await claimStoredIdentity()))
      return { ...fromSecret(ed25519.utils.randomSecretKey()), throwaway: true };
    let secret = await get<Uint8Array>('device-secret');
    if (!secret) {
      secret = ed25519.utils.randomSecretKey();
      await set('device-secret', secret);
    }
    return fromSecret(secret);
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
