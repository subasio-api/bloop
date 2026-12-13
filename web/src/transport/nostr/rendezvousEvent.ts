import { schnorr } from '@noble/curves/secp256k1.js';
import { blake3 } from '@noble/hashes/blake3.js';
import { bytesToHex, hexToBytes } from '@noble/hashes/utils.js';
import { BLOOP_KIND, eventId, isExpired, isValidEvent, type NostrEvent } from './event.ts';
import { SEALED_LEN, sealRecord, type Slot } from '../../lib/rendezvous.ts';

// A presence record as a Nostr event, as `net/src/nostr.rs` makes them: Bloop's addressable kind (a relay
// keeps only the newest per author and `d`), authored by the slot's own key, a `d` made from that key, the
// sealed record in base64, and a short life.

/** Bloop's addressable kind (`event.ts`), shared with room signaling; the `d` keeps them apart. */
export const RENDEZVOUS_KIND = BLOOP_KIND;
/** The BLAKE3 context for a presence event's `d`: the same in `net/src/nostr.rs`. */
const D_CONTEXT = 'bloop 2026-12 nostr presence d v1';

/** The `d` tag of the slot whose author (x-only key, hex) is `author`: 16 bytes in hex, made from it. */
export const presenceD = (author: string): string =>
  bytesToHex(blake3(hexToBytes(author), { context: new TextEncoder().encode(D_CONTEXT) }).subarray(0, 16));
/** How long an event lives. Presence is republished far more often than this. */
export const LIFETIME_S = 2 * 60 * 60;

const toBase64 = (b: Uint8Array) => btoa(String.fromCharCode(...b));
const fromBase64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

/**
 * The signed event carrying `published` (and a 1-on-1 `knock`) for the slot's reader, made at `createdAt`
 * (seconds). `sealed` is a record sealed elsewhere for this slot (the desktop app's Rust side, which adds its
 * endpoint); one of the wrong size is not sent, and the plain presence record goes instead.
 */
export async function slotEvent(
  slot: Slot,
  published: number,
  createdAt: number,
  extra: { sealed?: Uint8Array; knock?: number } = {},
): Promise<NostrEvent> {
  const { sealed, knock } = extra;
  const record = sealed?.length === SEALED_LEN ? sealed : await sealRecord(slot, { published, knock });
  const unsigned = {
    pubkey: slot.author,
    created_at: createdAt,
    kind: RENDEZVOUS_KIND,
    tags: [
      ['d', presenceD(slot.author)],
      ['expiration', String(createdAt + LIFETIME_S)],
    ],
    content: toBase64(record),
  };
  const id = eventId(unsigned);
  return { ...unsigned, id, sig: bytesToHex(schnorr.sign(hexToBytes(id), slot.nostrSecret)) };
}

/**
 * The sealed record in an event a relay sent, or undefined: forged, altered, not this kind, expired at
 * `now` (seconds) or never short-lived. Opening it is the caller's job.
 */
export function sealedIn(e: unknown, now: number): { author: string; sealed: Uint8Array } | undefined {
  if (!isValidEvent(e) || e.kind !== RENDEZVOUS_KIND || isExpired(e, now)) return undefined;
  if (!e.tags.some((t) => t[0] === 'd' && t[1] === presenceD(e.pubkey))) return undefined;
  try {
    return { author: e.pubkey, sealed: fromBase64(e.content) };
  } catch {
    return undefined;
  }
}
