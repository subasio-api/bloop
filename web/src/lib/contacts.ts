import { createStore, del, get, set, values } from 'idb-keyval';
import { withExchange, withSuggestionDismissed, withTrust } from './trust.ts';

/** How someone became a contact: Add a person (pairing), "Save to my people" in a room, or Link my device. */
export type ContactSource = 'paired' | 'room' | 'linked';

/** Someone this device paired with, saved from a room, or one of your own linked devices. Kept only on this device, never sent anywhere. */
export interface Contact {
  /** Their identity key, hex: the contact's id. */
  key: string;
  name: string;
  /** The 256-bit secret only the two devices know: from pairing, or from both identity keys (`contactKey.ts`). */
  pairSecret: Uint8Array;
  /** Both people said the safety numbers matched (or it is your own linked device). */
  verified: boolean;
  added: number;
  /** Missing on contacts saved before rooms could save them: those came from pairing. */
  source?: ContactSource;
  /** The colour their desk had when saved (a theme colour, `var(--c-…)`). */
  color?: string;
  /** You said they may see your internet address (see `trust.ts`). Missing means not trusted. */
  trusted?: boolean;
  /** Transfers and messages exchanged, for the trust suggestion. */
  exchanges?: number;
  /** You turned the trust suggestion down (or removed trust), so it is not offered again. */
  suggestionDismissed?: boolean;
  /** "Always accept from <name>": their files arrive without asking. Linked devices always do. */
  alwaysAccept?: boolean;
}

export const sourceOf = (c: Pick<Contact, 'source'>): ContactSource => c.source ?? 'paired';

// Its own database, so contacts never mix with the room's saved state.
let store: ReturnType<typeof createStore> | undefined;
const db = () => (store ??= createStore('bloop-contacts', 'contacts'));

const listeners = new Set<() => void>();
/** Called after any contact is saved, changed or removed. Returns the unsubscribe. */
export function onContactsChange(f: () => void): () => void {
  listeners.add(f);
  return () => void listeners.delete(f);
}
const changed = () => listeners.forEach((f) => f());

export async function listContacts(): Promise<Contact[]> {
  return (await values<Contact>(db())).sort((a, b) => a.name.localeCompare(b.name));
}

export const getContact = (key: string) => get<Contact>(key, db());

/** Pairing again with someone already saved updates them (a new secret, the name they use now). */
export const saveContact = (c: Contact) => set(c.key, c, db()).then(changed);

export const removeContact = (key: string) => del(key, db()).then(changed);

let changes: Promise<unknown> = Promise.resolve();

/** Runs one read-and-write at a time, so no change is lost to another. */
function queued<T>(f: () => Promise<T>): Promise<T> {
  const run = changes.then(f);
  changes = run.catch(() => {});
  return run;
}

/** Changes one saved contact (never creates one). */
const change = (key: string, f: (c: Contact) => Contact) =>
  queued(async () => {
    const c = await getContact(key);
    if (c) await saveContact(f(c));
  });

/**
 * What saving `add` over `old` gives, or undefined for no change. Someone already saved stays as they are
 * (a pairing secret, a chosen name and trust are never replaced from a room); linking only marks an
 * existing contact as your own device.
 */
export function merged(old: Contact | undefined, add: Contact): Contact | undefined {
  if (!old) return add;
  if (add.source !== 'linked' || old.source === 'linked') return undefined;
  return { ...old, source: 'linked', verified: true, trusted: add.trusted ?? old.trusted };
}

/** Saves someone met in a room or a linked device. Resolves true when something was written. */
export const addContact = (add: Contact) =>
  queued(async () => {
    const next = merged(await getContact(add.key), add);
    if (next) await saveContact(next);
    return next !== undefined;
  });

/** Resolves once the new trust level is written. Removing trust is saved the moment it is chosen. */
export const setTrusted = (key: string, trusted: boolean) => change(key, (c) => withTrust(c, trusted));

/** One more transfer or message with this contact. */
export const noteExchange = (key: string) => change(key, withExchange);

/** "Always accept from <name>" on or off. */
export const setAlwaysAccept = (key: string, on: boolean) =>
  change(key, (c) => ({ ...c, alwaysAccept: on }));

export const dismissTrustSuggestion =(key: string) => change(key, withSuggestionDismissed);
