import { schnorr } from '@noble/curves/secp256k1.js';
import { bytesToHex, hexToBytes } from '@noble/hashes/utils.js';
import { eventId, isValidEvent, type NostrEvent } from './event.ts';
import { sealRecord, type Slot } from '../../lib/rendezvous.ts';

// A presence record as a Nostr event, as `net/src/nostr.rs` makes them: an addressable kind (a relay keeps only
// the newest per author), authored by the slot's own key, the sealed record in base64, and a short life.

/** NIP-78 application data, an addressable kind. */
export const RENDEZVOUS_KIND = 30078;
/** How long an event lives. Presence is republished far more often than this. */
export const LIFETIME_S = 2 * 60 * 60;

const toBase64 = (b: Uint8Array) => btoa(String.fromCharCode(...b));
const fromBase64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

/** The signed event carrying `published` for the slot's reader, made at `createdAt` (seconds). */
export async function slotEvent(slot: Slot, published: number, createdAt: number): Promise<NostrEvent> {
  const unsigned = {
    pubkey: slot.author,
    created_at: createdAt,
    kind: RENDEZVOUS_KIND,
    tags: [
      ['d', ''],
      ['expiration', String(createdAt + LIFETIME_S)],
    ],
    content: toBase64(await sealRecord(slot, { published })),
  };
  const id = eventId(unsigned);
  return { ...unsigned, id, sig: bytesToHex(schnorr.sign(hexToBytes(id), slot.nostrSecret)) };
}

/**
 * The sealed record in an event a relay sent, or undefined: forged, altered, not this kind, expired at
 * `now` (seconds) or never short-lived. Opening it is the caller's job.
 */
export function sealedIn(e: unknown, now: number): { author: string; sealed: Uint8Array } | undefined {
  if (!isValidEvent(e) || e.kind !== RENDEZVOUS_KIND) return undefined;
  const expires = Number(e.tags.find((t) => t[0] === 'expiration')?.[1]);
  if (!Number.isFinite(expires) || expires <= now) return undefined;
  try {
    return { author: e.pubkey, sealed: fromBase64(e.content) };
  } catch {
    return undefined;
  }
}
