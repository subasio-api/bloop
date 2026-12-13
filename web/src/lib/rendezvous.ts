import { ed25519 } from '@noble/curves/ed25519.js';
import { schnorr } from '@noble/curves/secp256k1.js';
import { hkdf } from '@noble/hashes/hkdf.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex, concatBytes, hexToBytes, utf8ToBytes } from '@noble/hashes/utils.js';

// The web side of `net/src/rendezvous.rs` and `record.rs`: how two devices that know each other find each other
// with no server and no fixed address. Both sides derive the same keys from their shared secret each day, per
// direction; anyone else sees a key that looks random and changes daily. `net/tests/rendezvous_web.rs` checks
// that a record sealed here opens there.

const CONTEXT = 'bloop/rendezvous/v1';
const NONCE = 12;
const TAG = 16;
const PLAIN_LEN = 860;
const FORMAT = 1;
const DAY_SECS = 86_400;
/** Bytes of every sealed record, whatever it says. */
export const SEALED_LEN = NONCE + PLAIN_LEN + TAG;

/** What a presence record says: when it was made. A web device has no address to give (it publishes none). */
export interface PresenceRecord {
  /** Seconds since 1970. 0 means "I have closed": a goodbye, older than any window. */
  published: number;
  /** Since when (seconds) the device has waited for the reader in your 1-on-1 (item 27); absent when it isn't. */
  knock?: number;
}

/** The tag before a knock time, after the onion address (`net/src/record.rs` `KNOCK`). */
const KNOCK = 1;

/** Days since 1970 (UTC): the slot a record is published under. */
export const dayOf = (ms: number) => Math.floor(ms / 1000 / DAY_SECS);

const be32 = (n: number) => new Uint8Array([n >>> 24, (n >>> 16) & 255, (n >>> 8) & 255, n & 255]);

/** One day and one direction: where a record lives, and the keys that sign and open it. */
export interface Slot {
  day: number;
  /** The Ed25519 key a Mainline DHT value would be published under; binds the seal to this slot. */
  slotKey: Uint8Array;
  /** The Nostr author (x-only secp256k1, hex) its events are published and fetched under. */
  author: string;
  nostrSecret: Uint8Array;
  sealKey: Uint8Array;
}

function derive(pairSecret: Uint8Array, from: string, to: string, day: number): Slot {
  const info = (what: string) =>
    concatBytes(utf8ToBytes(`${CONTEXT}/${what}/`), be32(day), hexToBytes(from), hexToBytes(to));
  const expand = (what: string) => hkdf(sha256, pairSecret, undefined, info(what), 32);
  let nostrSecret = expand('nostr');
  // Not a valid secp256k1 secret (about 1 in 2^128): hash and try again, as the Rust side does.
  for (;;) {
    try {
      schnorr.getPublicKey(nostrSecret);
      break;
    } catch {
      nostrSecret = sha256(nostrSecret);
    }
  }
  return {
    day,
    slotKey: ed25519.getPublicKey(expand('slot')),
    author: bytesToHex(schnorr.getPublicKey(nostrSecret)),
    nostrSecret,
    sealKey: expand('seal'),
  };
}

/** The slot this device publishes in, for `them` to read. Keys are identity keys in hex. */
export const outgoingSlot = (pairSecret: Uint8Array, me: string, them: string, day: number) =>
  derive(pairSecret, me, them, day);

/** The slot `them` publishes in, for this device to read. */
export const incomingSlot = (pairSecret: Uint8Array, me: string, them: string, day: number) =>
  derive(pairSecret, them, me, day);

const aad = (slot: Slot) => concatBytes(utf8ToBytes(`${CONTEXT}/record/`), be32(slot.day), slot.slotKey);

const aesKey = (slot: Slot, use: KeyUsage) =>
  crypto.subtle.importKey('raw', slot.sealKey as BufferSource, 'AES-GCM', false, [use]);

/** The padded plain bytes, always 860 long: 2 for the body length, the body, then zeros. */
export function encodeRecord(r: PresenceRecord): Uint8Array {
  const knock = r.knock === undefined ? 0 : 9;
  const body = new Uint8Array(1 + 8 + 1 + 1 + 1 + 1 + knock);
  body[0] = FORMAT;
  new DataView(body.buffer).setBigUint64(1, BigInt(r.published));
  // no endpoint, no relays, no direct addresses, no onion address: all zero
  if (r.knock !== undefined) {
    body[13] = KNOCK;
    new DataView(body.buffer).setBigUint64(14, BigInt(r.knock));
  }
  const plain = new Uint8Array(PLAIN_LEN);
  new DataView(plain.buffer).setUint16(0, body.length);
  plain.set(body, 2);
  return plain;
}

/**
 * Reads any record the Rust side writes, laid out as `net/src/record.rs` does. Its addresses are stepped over
 * (only the time and a knock matter here). Undefined if malformed.
 */
export function decodeRecord(plain: Uint8Array): PresenceRecord | undefined {
  if (plain.length !== PLAIN_LEN) return undefined;
  const view = new DataView(plain.buffer, plain.byteOffset, plain.length);
  const len = view.getUint16(0);
  if (len < 13 || 2 + len > PLAIN_LEN) return undefined;
  if (plain.subarray(2 + len).some((b) => b !== 0)) return undefined;
  if (plain[2] !== FORMAT) return undefined;
  const end = 2 + len;
  let at = 11;
  const take = (n: number) => (at + n <= end ? ((at += n), at - n) : undefined);
  const byte = () => {
    const i = take(1);
    return i === undefined ? undefined : plain[i];
  };
  const text = () => {
    const n = byte();
    return n !== undefined && take(n) !== undefined;
  };
  const endpoint = byte();
  if (endpoint === undefined || endpoint > 1 || (endpoint === 1 && take(32) === undefined)) return undefined;
  const relays = byte();
  if (relays === undefined) return undefined;
  for (let i = 0; i < relays; i++) if (!text()) return undefined;
  const direct = byte();
  if (direct === undefined) return undefined;
  for (let i = 0; i < direct; i++) {
    const family = byte();
    if ((family !== 4 && family !== 6) || take(family === 4 ? 6 : 18) === undefined) return undefined;
  }
  if (!text()) return undefined;
  const record: PresenceRecord = { published: Number(view.getBigUint64(3)) };
  if (at === end) return record;
  if (byte() !== KNOCK) return undefined;
  const knock = take(8);
  if (knock === undefined || at !== end) return undefined;
  return { ...record, knock: Number(view.getBigUint64(knock)) };
}

/** Seals a record for the slot's reader; the result is always `SEALED_LEN` bytes. */
export async function sealRecord(slot: Slot, r: PresenceRecord): Promise<Uint8Array> {
  const iv = crypto.getRandomValues(new Uint8Array(NONCE));
  const ct = await crypto.subtle.encrypt(
    { name: 'AES-GCM', iv, additionalData: aad(slot) as BufferSource },
    await aesKey(slot, 'encrypt'),
    encodeRecord(r) as BufferSource,
  );
  return concatBytes(iv, new Uint8Array(ct));
}

/** Opens a record found in this slot. Anything not sealed for it (another slot, day or key) gives undefined. */
export async function openRecord(slot: Slot, sealed: Uint8Array): Promise<PresenceRecord | undefined> {
  if (sealed.length !== SEALED_LEN) return undefined;
  try {
    const plain = await crypto.subtle.decrypt(
      { name: 'AES-GCM', iv: sealed.subarray(0, NONCE) as BufferSource, additionalData: aad(slot) as BufferSource },
      await aesKey(slot, 'decrypt'),
      sealed.subarray(NONCE) as BufferSource,
    );
    return decodeRecord(new Uint8Array(plain));
  } catch {
    return undefined;
  }
}
