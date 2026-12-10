import type { RoomCode } from '@bloop/shared';
import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex, utf8ToBytes } from '@noble/hashes/utils.js';
import { b64, unb64 } from '../../lib/crypto.ts';

/**
 * What a room's signaling on public Nostr relays (and WebSocket trackers) is keyed by, both made from
 * the whole room code: the topic its events are tagged with (so rooms with the same number don't
 * meet) and the AES-256-GCM key every body is sealed with (so relays and trackers see only ciphertext).
 * The tracker socket uses these too.
 */
export interface RoomKeys {
  topic: string;
  key: CryptoKey;
}

/**
 * PBKDF2 rounds. A room code is short (a number and two words of 256), so anyone who records a
 * topic can try every code; the rounds make each try cost as much as a join does here. The PAKE,
 * not this, is what keeps the code safe from the people it was not given to (see PROGRESS.md).
 */
export const ROUNDS = 300_000;

const SALT = new TextEncoder().encode('bloop/nostr-room/v1');

export async function roomKeys(code: RoomCode, rounds = ROUNDS): Promise<RoomKeys> {
  const secret = new TextEncoder().encode(`${code.nameplate}|${code.password}`);
  const base = await crypto.subtle.importKey('raw', secret, 'PBKDF2', false, ['deriveBits']);
  const bits = new Uint8Array(
    await crypto.subtle.deriveBits(
      { name: 'PBKDF2', hash: 'SHA-256', salt: SALT, iterations: rounds },
      base,
      48 * 8,
    ),
  );
  const key = await crypto.subtle.importKey('raw', bits.slice(16), 'AES-GCM', false, [
    'encrypt',
    'decrypt',
  ]);
  return { topic: bytesToHex(bits.slice(0, 16)), key };
}

/**
 * The WebSocket-tracker swarm a room meets in: 20 bytes made from the topic, as the binary string
 * (one character per byte) trackers take for `info_hash`.
 */
export function infoHash(keys: RoomKeys): string {
  return String.fromCharCode(...sha256(utf8ToBytes(`bloop/tracker/v1|${keys.topic}`)).slice(0, 20));
}

/** Bound to the topic and the event's signing key, so a sealed body can't be re-sent under another. */
const aad = (keys: RoomKeys, pubkey: string) => new TextEncoder().encode(`${keys.topic}|${pubkey}`);

/** The event content: base64 of a random 12-byte nonce, then the ciphertext of the JSON body. */
export async function sealBody(keys: RoomKeys, pubkey: string, body: unknown): Promise<string> {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const plain = new TextEncoder().encode(JSON.stringify(body));
  const ct = await crypto.subtle.encrypt(
    { name: 'AES-GCM', iv, additionalData: aad(keys, pubkey) },
    keys.key,
    plain,
  );
  const out = new Uint8Array(12 + ct.byteLength);
  out.set(iv);
  out.set(new Uint8Array(ct), 12);
  return b64(out);
}

/** The JSON body, or null if the content was not sealed with this room's key by this signer. */
export async function openBody(keys: RoomKeys, pubkey: string, content: string): Promise<unknown> {
  try {
    const raw = unb64(content);
    if (raw.length < 12 + 16) return null;
    const plain = await crypto.subtle.decrypt(
      { name: 'AES-GCM', iv: raw.subarray(0, 12), additionalData: aad(keys, pubkey) },
      keys.key,
      raw.subarray(12),
    );
    return JSON.parse(new TextDecoder().decode(plain));
  } catch {
    return null;
  }
}
