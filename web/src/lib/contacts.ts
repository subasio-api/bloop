import { createStore, del, get, set, values } from 'idb-keyval';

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
