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
 * Bloop's own Nostr kind for contacts' presence: addressable (30000–39999) and unassigned in the NIP
 * registry. NIP-78's application-data kind (presence used it before) is read-restricted on relays that
 * follow the September 2026 NIP-78 AUTH rule. A relay keeps only the newest event per author and `d`
 * tag, which is what a presence record wants, and forgets it at its NIP-40 `expiration`; readers
 * enforce the expiration themselves too (`isExpired`).
 */
export const BLOOP_KIND = 37571;
/**
 * Room and lobby signaling events (`d` is the room's topic): the regular kind of the same number, so a
 * relay stores and passes on every one. On the addressable kind public relays (strfry, primal) kept and
 * passed on only the newest of a burst from one author, and a handshake is a burst: 1–2 of 8 arrived
 * (item 9, checked against nos.lol and relay.primal.net). Ephemeral kinds (rooms used one before) are
 * dropped by some relays. Each event still expires (NIP-40), on relays and at readers.
 */
export const ROOM_KIND = 7571;

/** Addressable kinds: a relay keeps only the newest event per author, kind and `d`. */
const isAddressable = (kind: number) => kind >= 30000 && kind < 40000;
/** How long a room event lives on a relay that keeps it (NIP-40). */
export const ROOM_LIFETIME_S = 600;

const HEX64 = /^[0-9a-f]{64}$/;

/**
 * NIP-40: the event's `expiration` is missing, malformed or not after `nowS` (seconds). Bloop's
 * events always carry one, so one without it is not Bloop's or is altered.
 */
export function isExpired(e: NostrEvent, nowS: number): boolean {
  const at = Number(e.tags.find((t) => t[0] === 'expiration')?.[1]);
  return !Number.isFinite(at) || at <= nowS;
}

/** NIP-01: the id is the SHA-256 of the event's fields serialised in a fixed order. */
export function eventId(e: Omit<NostrEvent, 'id' | 'sig'>): string {
  const fields = [0, e.pubkey, e.created_at, e.kind, e.tags, e.content];
  return bytesToHex(sha256(utf8ToBytes(JSON.stringify(fields))));
}

/**
 * A throwaway signing key: one per room session, so events from two sessions can't be linked.
 *
 * Its events' `created_at` never goes back. On an addressable kind it goes up one second at least each
 * time: a relay keeps (and passes on) such an event only if it is newer than the one it replaces, so
 * two from the same second would lose one (NIP-01 keeps the lower id on a tie). Regular kinds (rooms)
 * keep the clock's time, so a burst doesn't run ahead of it.
 */
export class NostrKey {
  private readonly secret = schnorr.utils.randomSecretKey();
  readonly pubkey = bytesToHex(schnorr.getPublicKey(this.secret));
  private last = 0;

  /** With `lifetimeS`, the event gets an `expiration` tag (NIP-40) that long after its `created_at`. */
  sign(kind: number, tags: string[][], content: string, now = Date.now(), lifetimeS?: number): NostrEvent {
    this.last = Math.max(Math.floor(now / 1000), this.last + (isAddressable(kind) ? 1 : 0));
    const unsigned = {
      pubkey: this.pubkey,
      created_at: this.last,
      kind,
      tags: lifetimeS === undefined ? tags : [...tags, ['expiration', String(this.last + lifetimeS)]],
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
