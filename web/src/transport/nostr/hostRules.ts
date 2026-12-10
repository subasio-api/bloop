/**
 * The rules the Worker enforced, now kept by the room's host when signaling has no server (Nostr
 * relays, trackers): who may see whom, how fast newcomers may knock, and the host's token. The same
 * cases as `signal/src/admit.test.ts` and `lock.test.ts` run against these (`hostRules.test.ts`).
 */

/** What the host knows about each device in the room: only two flags. */
export interface Member {
  /** This device made the room (or holds its token): it decides who gets in. */
  host: boolean;
  /** The host let it in (or it is the host). A device still waiting can only talk to the host. */
  approved: boolean;
}

/** Two devices may exchange messages only if both are let in, or one of them is the host. */
export function canSee(a: Member | null | undefined, b: Member | null | undefined): boolean {
  if (!a || !b) return false;
  return (a.approved && b.approved) || a.host || b.host;
}

/** At most `limit` events in each window of `windowMs`. */
export class RateLimiter {
  private start = 0;
  private count = 0;
  constructor(
    private readonly limit: number,
    private readonly windowMs: number,
  ) {}
  allow(now = Date.now()): boolean {
    if (now - this.start >= this.windowMs) {
      this.start = now;
      this.count = 0;
    }
    return ++this.count <= this.limit;
  }
}

const JOIN_LIMIT = 5;
const JOIN_WINDOW_MS = 60_000;
const MAX_TRACKED = 500;

/**
 * At most `limit` join attempts a minute per sender. Without a server there is no IP address to go
 * by, so the sender is its signing key or tracker id (the room also caps all newcomers together).
 */
export class JoinLimiter {
  private by = new Map<string, RateLimiter>();
  constructor(
    private readonly limit = JOIN_LIMIT,
    private readonly windowMs = JOIN_WINDOW_MS,
  ) {}
  allow(sender: string, now = Date.now()): boolean {
    let r = this.by.get(sender);
    if (!r) {
      // Never grow without bound: when full, forget everyone (a fresh minute for all is harmless).
      if (this.by.size >= MAX_TRACKED) this.by.clear();
      r = new RateLimiter(this.limit, this.windowMs);
      this.by.set(sender, r);
    }
    return r.allow(now);
  }
}

/** The creator's secret for approving and locking: 128 random bits, never sent to another device. */
export function newHostToken(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return btoa(String.fromCharCode(...bytes))
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '');
}

/** Compares in time that doesn't depend on where the strings differ. */
function same(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let d = 0;
  for (let i = 0; i < a.length; i++) d |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return d === 0;
}

/** True only when a host token exists and the offered one is exactly it. */
export function canLock(stored: string | undefined | null, offered: unknown): boolean {
  return (
    typeof stored === 'string' &&
    stored.length > 0 &&
    typeof offered === 'string' &&
    same(stored, offered)
  );
}
