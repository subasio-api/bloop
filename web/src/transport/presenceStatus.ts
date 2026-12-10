/** A record older than this (seconds) no longer counts: its device closed without a goodbye (a crash, no network). */
export const WINDOW_S = 150;

/** What a contact's newest record said. */
export interface Seen {
  /** When its event was made, seconds: a newer one replaces an older one. */
  created: number;
  /** The time the record says it was made; 0 is a goodbye. */
  published: number;
}

/** Whether the person has bloop open: a record that is not a goodbye and is recent, as of `now` (seconds). */
export function isOpen(seen: Seen | undefined, now: number): boolean {
  return !!seen && seen.published > 0 && now - seen.published < WINDOW_S && seen.published - now < WINDOW_S;
}

// What the screens read. The publishing and watching (`presence.ts`) load later and fill this in.

/** Each contact's newest record. */
export const seen = new Map<string, Seen>();
const listeners = new Set<() => void>();
export const notify = () => listeners.forEach((f) => f());

/** Called when anyone's status may have changed. Returns the unsubscribe. */
export function onPresenceChange(f: () => void): () => void {
  listeners.add(f);
  return () => void listeners.delete(f);
}

/** Whether this contact has bloop open, as of their last record. */
export const isOpenNow = (key: string, now = Date.now()) => isOpen(seen.get(key), now / 1000);
