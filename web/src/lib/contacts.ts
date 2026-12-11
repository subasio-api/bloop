import { createStore, del, get, promisifyRequest, set, values } from 'idb-keyval';
import { withExchange, withSuggestionDismissed, withTrust } from './trust.ts';
import { untrustLog } from './untrustLog.ts';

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

const untrusted = untrustLog();
const finishing = new Set<string>();

/**
 * Removals of trust noted but maybe never written (the page closed first): applied to what is read,
 * and written now. A write that finds the contact untrusted already changes nothing, so it ends there.
 */
function withRemovals<T extends Contact | undefined>(c: T, open: Map<string, string>): T {
  const mark = c && open.get(c.key);
  if (!c || mark === undefined) return c;
  if (!finishing.has(c.key)) {
    finishing.add(c.key);
    void readWrite(c.key, (now) => (now?.trusted ? withTrust(now, false) : undefined))
      .then(() => untrusted.clear(c.key, mark))
      .finally(() => finishing.delete(c.key));
  }
  return withTrust(c, false) as T;
}

export async function listContacts(): Promise<Contact[]> {
  const open = untrusted.open();
  const all = (await values<Contact>(db())).map((c) => withRemovals(c, open));
  return all.sort((a, b) => a.name.localeCompare(b.name));
}

export const getContact = async (key: string) => {
  const open = untrusted.open();
  return withRemovals(await get<Contact>(key, db()), open);
};

/** Pairing again with someone already saved updates them (a new secret, the name they use now). */
export const saveContact = (c: Contact) => set(c.key, c, db()).then(changed);

export const removeContact = (key: string) => del(key, db()).then(changed);

/**
 * Reads one contact and writes what `f` makes of it (nothing for undefined) in one transaction: no
 * change is lost to another, and one made just before the page closes is not half done (a read in one
 * transaction and the write never started). Resolves true when something was written.
 */
const readWrite = (key: string, f: (c: Contact | undefined) => Contact | undefined) =>
  db()('readwrite', (store) => {
    let wrote = false;
    const req = store.get(key);
    req.onsuccess = () => {
      const next = f(req.result as Contact | undefined);
      if (next) {
        store.put(next, key);
        wrote = true;
      }
    };
    return promisifyRequest(store.transaction).then(() => wrote);
  }).then((wrote) => {
    if (wrote) changed();
    return wrote;
  });

/** Changes one saved contact (never creates one). */
const change = (key: string, f: (c: Contact) => Contact) =>
  readWrite(key, (c) => c && f(c)).then(() => undefined);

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
export const addContact = (add: Contact) => readWrite(add.key, (old) => merged(old, add));

/**
 * Resolves once the new trust level is written. Removing trust holds from the moment it is chosen,
 * even if the page closes before the write (`untrustLog.ts`).
 */
export function setTrusted(key: string, trusted: boolean): Promise<void> {
  if (trusted) {
    untrusted.clear(key);
    return change(key, (c) => withTrust(c, true));
  }
  const mark = untrusted.note(key);
  return change(key, (c) => withTrust(c, false)).then(() => untrusted.clear(key, mark));
}

/** One more transfer or message with this contact. */
export const noteExchange = (key: string) => change(key, withExchange);

/** "Always accept from <name>" on or off. */
export const setAlwaysAccept = (key: string, on: boolean) =>
  change(key, (c) => ({ ...c, alwaysAccept: on }));

export const dismissTrustSuggestion =(key: string) => change(key, withSuggestionDismissed);
