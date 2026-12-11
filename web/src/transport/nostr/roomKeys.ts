import type { RoomCode } from '@bloop/shared';
import { blake3 } from '@noble/hashes/blake3.js';
import { bytesToHex } from '@noble/hashes/utils.js';
import { b64, unb64 } from '../../lib/crypto.ts';

/**
 * What signaling on public Nostr relays is keyed by: the topic its events carry as their `d` tag (so
 * rooms don't meet each other) and the AES-256-GCM key every body is sealed with (so relays see only
 * ciphertext). Both come from one input by fast, domain-separated derivations: BLAKE3 with its own
 * context for the topic, HKDF-SHA256 with its own info for the key, so neither reveals the other.
 */
export interface RoomKeys {
  topic: string;
  key: CryptoKey;
}

type Use = 'room' | 'lobby';

const enc = new TextEncoder();
const SALT = enc.encode('bloop/nostr/v2');

async function keysFrom(input: string, use: Use): Promise<RoomKeys> {
  const ikm = enc.encode(input);
  const context = enc.encode(`bloop 2026-12 nostr ${use} d v1`);
  const topic = bytesToHex(blake3(ikm, { context }).subarray(0, 16));
  const base = await crypto.subtle.importKey('raw', ikm, 'HKDF', false, ['deriveKey']);
  const key = await crypto.subtle.deriveKey(
    { name: 'HKDF', hash: 'SHA-256', salt: SALT, info: enc.encode(`bloop ${use} body key v1`) },
    base,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt', 'decrypt'],
  );
  return { topic, key };
}

/**
 * The room's own keys. A room with a secret (every room a host makes) is keyed by it alone, so its
 * words can change and old links keep working; anything else (a 1-on-1, the self-test: long random
 * passwords) by the whole code. No slow hashing: the input is 128 bits or more either way.
 */
export const roomKeys = (code: RoomCode): Promise<RoomKeys> =>
  keysFrom(code.secret ? `secret|${code.secret}` : `code|${code.nameplate}|${code.password}`, 'room');

/**
 * The lobby where someone who has only the spoken code asks the host for the room's secret, made from
 * the whole spoken code (number and both words), so a wrong word finds nobody. A spoken code is short,
 * so anyone who records a lobby event can guess it offline: what keeps the room safe from them is the
 * host's Allow and the safety code (owner decision, `OWNER_DECISIONS.md`), as before.
 */
export const lobbyKeys = (nameplate: string, words: string): Promise<RoomKeys> =>
  keysFrom(`code|${nameplate}|${words}`, 'lobby');

/** Bound to the topic and the event's signing key, so a sealed body can't be re-sent under another. */
const aad = (keys: RoomKeys, pubkey: string) => enc.encode(`${keys.topic}|${pubkey}`);

/** The event content: base64 of a random 12-byte nonce, then the ciphertext of the JSON body. */
export async function sealBody(keys: RoomKeys, pubkey: string, body: unknown): Promise<string> {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const plain = enc.encode(JSON.stringify(body));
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
