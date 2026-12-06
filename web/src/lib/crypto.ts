import { blake3 } from '@noble/hashes/blake3.js';
import { tokenFor, type FruitToken } from './fruit.ts';

const enc = new TextEncoder();
export type Box = { iv: string; ct: string };

export const b64 = (u: Uint8Array) => btoa(Array.from(u, (c) => String.fromCharCode(c)).join(''));
export const unb64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

/** AES-GCM key for this pair's signaling messages, derived from the SPAKE2 output. */
export async function signalKey(pakeKey: Uint8Array): Promise<CryptoKey> {
  const base = await crypto.subtle.importKey('raw', pakeKey as BufferSource, 'HKDF', false, [
    'deriveKey',
  ]);
  return crypto.subtle.deriveKey(
    { name: 'HKDF', hash: 'SHA-256', salt: new Uint8Array(), info: enc.encode('bloop/v1/signal') },
    base,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt', 'decrypt'],
  );
}

/** Encrypts raw bytes. The box carries the random IV and the ciphertext. */
export async function sealRaw(key: CryptoKey, bytes: Uint8Array): Promise<Box> {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ct = await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, key, bytes as BufferSource);
  return { iv: b64(iv), ct: b64(new Uint8Array(ct)) };
}

/** Throws if the box was sealed with a different key, i.e. the other side used another room code. */
export async function openRaw(key: CryptoKey, box: Box): Promise<Uint8Array> {
  const pt = await crypto.subtle.decrypt(
    { name: 'AES-GCM', iv: unb64(box.iv) as BufferSource },
    key,
    unb64(box.ct) as BufferSource,
  );
  return new Uint8Array(pt);
}

export const seal = (key: CryptoKey, value: unknown): Promise<Box> =>
  sealRaw(key, enc.encode(JSON.stringify(value)));

export async function open<T>(key: CryptoKey, box: Box): Promise<T> {
  return JSON.parse(new TextDecoder().decode(await openRaw(key, box)));
}

export const fingerprint = (sdp: string) =>
  sdp.match(/a=fingerprint:(\S+ \S+)/i)?.[1].toLowerCase() ?? '';

/** Binds the room code (PAKE key) to both DTLS certificates. Same on both sides. */
export function sessionHash(pakeKey: Uint8Array, fpA: string, fpB: string): Uint8Array {
  const fps = enc.encode([fpA, fpB].sort().join('|'));
  const msg = new Uint8Array(pakeKey.length + fps.length);
  msg.set(pakeKey);
  msg.set(fps, pakeKey.length);
  return blake3(msg);
}

export const safetyCode = (hash: Uint8Array): FruitToken[] => Array.from(hash.slice(0, 4), tokenFor);
