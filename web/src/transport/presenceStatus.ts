/** A record older than this (seconds) no longer counts: its device closed without a goodbye (a crash, no network). */
export const WINDOW_S = 150;

/** What a contact's newest record said. */
export interface Seen {
  /** When its event was made, seconds: a newer one replaces an older one. */
  created: number;
  /** The time the record says it was made; 0 is a goodbye. */
  published: number;
  /** Since when they have waited for you in your 1-on-1 (item 27), if they are. */
  knock?: number;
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

/** Whether this contact waits for you in your 1-on-1 now: their record is open and says so. */
export const isKnocking = (key: string, now = Date.now()) => {
  const s = seen.get(key);
  return isOpen(s, now / 1000) && s?.knock !== undefined;
};

// This device's own knocks: since when (seconds) it has waited in a 1-on-1 for each contact. Presence puts the
// time in that contact's record, so their device (browser or app) can say you are waiting.
const myKnocks = new Map<string, number>();
const knockListeners = new Set<() => void>();

/** Starts (a time in seconds) or ends (undefined) this device's wait for `key` in your 1-on-1. */
export function setKnock(key: string, since: number | undefined): void {
  if (myKnocks.get(key) === since) return;
  if (since === undefined) myKnocks.delete(key);
  else myKnocks.set(key, since);
  knockListeners.forEach((f) => f());
}

/** Since when this device has waited for `key`, if it is waiting. */
export const myKnock = (key: string) => myKnocks.get(key);

/** Called when this device starts or stops waiting for someone. Returns the unsubscribe. */
export function onKnockChange(f: () => void): () => void {
  knockListeners.add(f);
  return () => void knockListeners.delete(f);
}
