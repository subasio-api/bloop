import { schnorr } from '@noble/curves/secp256k1.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex, hexToBytes, utf8ToBytes } from '@noble/hashes/utils.js';

/** A signed Nostr event (NIP-01). */
export interface NostrEvent {
  id: string;
  pubkey: string;
  created_at: number;
  kind: number;
  tags: string[][];
  content: string;
  sig: string;
}

/**
 * Room signaling events. In the ephemeral range (20000–29999), so relays pass them on to whoever is
 * subscribed and store nothing.
 */
export const ROOM_KIND = 23571;

const HEX64 = /^[0-9a-f]{64}$/;

/** NIP-01: the id is the SHA-256 of the event's fields serialised in a fixed order. */
export function eventId(e: Omit<NostrEvent, 'id' | 'sig'>): string {
  const fields = [0, e.pubkey, e.created_at, e.kind, e.tags, e.content];
  return bytesToHex(sha256(utf8ToBytes(JSON.stringify(fields))));
}

/** A throwaway signing key: one per room session, so events from two sessions can't be linked. */
export class NostrKey {
  private readonly secret = schnorr.utils.randomSecretKey();
  readonly pubkey = bytesToHex(schnorr.getPublicKey(this.secret));

  sign(kind: number, tags: string[][], content: string, now = Date.now()): NostrEvent {
    const unsigned = {
      pubkey: this.pubkey,
      created_at: Math.floor(now / 1000),
      kind,
      tags,
      content,
    };
    const id = eventId(unsigned);
    return { ...unsigned, id, sig: bytesToHex(schnorr.sign(hexToBytes(id), this.secret)) };
  }
}

/** The event is well formed, its id matches its fields, and its signature is good. */
export function isValidEvent(e: unknown): e is NostrEvent {
  if (!e || typeof e !== 'object') return false;
  const v = e as Record<string, unknown>;
  if (typeof v.id !== 'string' || !HEX64.test(v.id)) return false;
  if (typeof v.pubkey !== 'string' || !HEX64.test(v.pubkey)) return false;
  if (typeof v.sig !== 'string' || !/^[0-9a-f]{128}$/.test(v.sig)) return false;
  if (!Number.isInteger(v.created_at) || !Number.isInteger(v.kind)) return false;
  if (typeof v.content !== 'string' || !Array.isArray(v.tags)) return false;
  if (!v.tags.every((t) => Array.isArray(t) && t.every((s) => typeof s === 'string'))) return false;
  const ev = v as unknown as NostrEvent;
  if (eventId(ev) !== ev.id) return false;
  try {
    return schnorr.verify(hexToBytes(ev.sig), hexToBytes(ev.id), hexToBytes(ev.pubkey));
  } catch {
    return false;
  }
}
