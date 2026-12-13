import type { Contact } from './contacts.ts';
import { isTrusted } from './trust.ts';

/**
 * One list of everyone saved on this device: your own linked devices pinned at the top, then the
 * people you paired with or saved from a room. Two separate choices per person, never mixed up:
 * - the privacy tier: `shielded` (they are only reached over Tor and never see your internet
 *   address) or `direct` (every path, including a direct one). Your own linked devices are direct.
 * - `autoAccept`: their files arrive without asking. Linked devices always do; for anyone else it is
 *   "Always accept from <name>". Changing one never changes the other.
 * Pure, so the rules are tested without storage.
 */

export type PrivacyTier = 'shielded' | 'direct';

export interface PersonEntry {
  key: string;
  name: string;
  /** Your own device: pinned at the top, direct and auto-accepted, always. */
  linked: boolean;
  tier: PrivacyTier;
  autoAccept: boolean;
  contact: Contact;
}

type Rules = Pick<Contact, 'source' | 'trusted' | 'alwaysAccept'>;

// A missing source is an old paired contact (`sourceOf`), so only an explicit 'linked' is linked.
const isLinked = (c: Pick<Contact, 'source'>) => c.source === 'linked';

export const tierOf = (c: Rules): PrivacyTier => (isLinked(c) || isTrusted(c) ? 'direct' : 'shielded');

export const autoAccepts = (c: Pick<Contact, 'source' | 'alwaysAccept'>): boolean =>
  isLinked(c) || c.alwaysAccept === true;

export function entryOf(c: Contact): PersonEntry {
  return {
    key: c.key,
    name: c.name,
    linked: isLinked(c),
    tier: tierOf(c),
    autoAccept: autoAccepts(c),
    contact: c,
  };
}

/** Linked devices first, then everyone else; each part by name (then key, so the order is stable). */
export function peopleBook(contacts: readonly Contact[]): PersonEntry[] {
  const byName = (a: PersonEntry, b: PersonEntry) =>
    a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }) || a.key.localeCompare(b.key);
  return contacts
    .map(entryOf)
    .sort((a, b) => Number(b.linked) - Number(a.linked) || byName(a, b));
}
