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

const knocks = (s: Seen | undefined, nowS: number) => isOpen(s, nowS) && s?.knock !== undefined;

/** A newer record from someone starts a knock (they were not knocking, or this is a new knock). */
export const knockStarted = (old: Seen | undefined, next: Seen, nowS: number): boolean =>
  knocks(next, nowS) && (!knocks(old, nowS) || old?.knock !== next.knock);

const incomingListeners = new Set<(key: string) => void>();

/** Called with a contact's key when they start knocking. Returns the unsubscribe. */
export function onIncoming(f: (key: string) => void): () => void {
  incomingListeners.add(f);
  return () => void incomingListeners.delete(f);
}

/** Saves the newest record from `key`, and tells `onIncoming` if it starts a knock. */
export function sawRecord(key: string, next: Seen, nowS = Date.now() / 1000): void {
  const started = knockStarted(seen.get(key), next, nowS);
  seen.set(key, next);
  notify();
  if (started) incomingListeners.forEach((f) => f(key));
}

// This device's own knocks: since when (seconds) it has waited for each contact. Presence puts the time in
// that contact's record, so their device (browser or app) shows Incoming. Two reasons knock, each on its
// own, so one ending never ends the other: waiting in your 1-on-1 (`room`), and files queued for them
// on this device (`queued`). The record holds only the earliest time: it can't tell which.

export type KnockSource = 'room' | 'queued';

const myKnocks = new Map<string, Partial<Record<KnockSource, number>>>();
const knockListeners = new Set<() => void>();

/** Starts (a time in seconds) or ends (undefined) one reason this device knocks for `key`. */
export function setKnock(key: string, since: number | undefined, source: KnockSource = 'room'): void {
  const now = myKnocks.get(key) ?? {};
  if (now[source] === since) return;
  const next = { ...now };
  if (since === undefined) delete next[source];
  else next[source] = since;
  if (Object.keys(next).length) myKnocks.set(key, next);
  else myKnocks.delete(key);
  knockListeners.forEach((f) => f());
}

/** Since when this device has knocked for `key` (the earliest reason), if it does. */
export function myKnock(key: string): number | undefined {
  const times = Object.values(myKnocks.get(key) ?? {});
  return times.length ? Math.min(...times) : undefined;
}

/** Everyone this device knocks for now. */
export const knockedFor = (): string[] => [...myKnocks.keys()];

/** Called when this device starts or stops waiting for someone. Returns the unsubscribe. */
export function onKnockChange(f: () => void): () => void {
  knockListeners.add(f);
  return () => void knockListeners.delete(f);
}
