import { hkdf } from '@noble/hashes/hkdf.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { concatBytes } from '@noble/hashes/utils.js';
import { cleanName } from '../people.ts';

/**
 * After pairing, each device sends the name it goes by, sealed with AES-256-GCM under a key from the
 * pair secret and the sender's identity key (so a reflected message never opens). An app message,
 * not part of the pairing protocol in `net/`.
 */
const key = (secret: Uint8Array, sender: Uint8Array, use: KeyUsage) =>
  crypto.subtle.importKey(
    'raw',
    hkdf(sha256, secret, undefined, concatBytes(new TextEncoder().encode('bloop/pair/v1/hello/'), sender), 32),
    'AES-GCM',
    false,
    [use],
  );

export async function sealHello(secret: Uint8Array, own: Uint8Array, name: string): Promise<Uint8Array> {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const plain = new TextEncoder().encode(JSON.stringify({ name }));
  const sealed = await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, await key(secret, own, 'encrypt'), plain);
  return concatBytes(iv, new Uint8Array(sealed));
}

/** The other device's name, or undefined if the message doesn't open or holds no name. */
export async function openHello(secret: Uint8Array, peer: Uint8Array, message: Uint8Array) {
  try {
    const plain = await crypto.subtle.decrypt(
      { name: 'AES-GCM', iv: message.slice(0, 12) },
      await key(secret, peer, 'decrypt'),
      message.slice(12),
    );
    return cleanName((JSON.parse(new TextDecoder().decode(plain)) as { name?: unknown }).name);
  } catch {
    return undefined;
  }
}
