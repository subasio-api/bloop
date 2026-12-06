import { RateLimiter } from './ice.ts';

/** What the room server remembers about each connection. Only ids and two flags: never names or keys. */
export interface Member {
  /** This connection holds the creator's token: it decides who may join. */
  host: boolean;
  /** The host let this connection in (or it is the host). Pending connections can only talk to the host. */
  approved: boolean;
}

/** Two connections may exchange messages only if both are approved, or one of them is the host. */
export function canSee(a: Member | null | undefined, b: Member | null | undefined): boolean {
  if (!a || !b) return false;
  return (a.approved && b.approved) || a.host || b.host;
}

export const JOIN_LIMIT = 5;
export const JOIN_WINDOW_MS = 60_000;
const MAX_TRACKED = 500;

/** At most `limit` new-device join attempts per address per minute. Remembers only a counter per address. */
export class JoinLimiter {
  private by = new Map<string, RateLimiter>();
  constructor(
    private limit = JOIN_LIMIT,
    private windowMs = JOIN_WINDOW_MS,
  ) {}
  allow(ip: string, now = Date.now()): boolean {
    let r = this.by.get(ip);
    if (!r) {
      // Never grow without bound: when full, forget everyone (a fresh minute for all is harmless).
      if (this.by.size >= MAX_TRACKED) this.by.clear();
      r = new RateLimiter(this.limit, this.windowMs);
      this.by.set(ip, r);
    }
    return r.allow(now);
  }
}
