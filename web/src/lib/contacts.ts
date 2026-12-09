import { createStore, del, get, set, values } from 'idb-keyval';
import { withExchange, withSuggestionDismissed, withTrust } from './trust.ts';

/** Someone this device paired with. Kept only on this device, never sent anywhere. */
export interface Contact {
  /** Their identity key, hex: the contact's id. */
  key: string;
  name: string;
  /** The 256-bit secret both devices took from pairing. */
  pairSecret: Uint8Array;
  /** Both people said the safety numbers matched. */
  verified: boolean;
  added: number;
  /** You said they may see your internet address (see `trust.ts`). Missing means not trusted. */
  trusted?: boolean;
  /** Transfers and messages exchanged, for the trust suggestion. */
  exchanges?: number;
  /** You turned the trust suggestion down (or removed trust), so it is not offered again. */
  suggestionDismissed?: boolean;
}

// Its own database, so contacts never mix with the room's saved state.
let store: ReturnType<typeof createStore> | undefined;
const db = () => (store ??= createStore('bloop-contacts', 'contacts'));

export async function listContacts(): Promise<Contact[]> {
  return (await values<Contact>(db())).sort((a, b) => a.name.localeCompare(b.name));
}

export const getContact = (key: string) => get<Contact>(key, db());

/** Pairing again with someone already saved updates them (a new secret, the name they use now). */
export const saveContact = (c: Contact) => set(c.key, c, db());

export const removeContact = (key: string) => del(key, db());

let changes: Promise<unknown> = Promise.resolve();

/** Changes one saved contact (never creates one). Changes run one at a time, so none is lost. */
function change(key: string, f: (c: Contact) => Contact): Promise<void> {
  const run = changes.then(async () => {
    const c = await getContact(key);
    if (c) await saveContact(f(c));
  });
  changes = run.catch(() => {});
  return run;
}

/** Resolves once the new trust level is written. Removing trust is saved the moment it is chosen. */
export const setTrusted = (key: string, trusted: boolean) => change(key, (c) => withTrust(c, trusted));

/** One more transfer or message with this contact. */
export const noteExchange = (key: string) => change(key, withExchange);

export const dismissTrustSuggestion = (key: string) => change(key, withSuggestionDismissed);
