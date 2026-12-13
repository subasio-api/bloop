import type { Contact } from '../lib/contacts.ts';
import { autoAccepts } from '../lib/peopleBook.ts';

/** The settings that decide whether a file is taken at once or asked about. */
export interface AcceptPrefs {
  /** "Ask me before receiving files" (on unless the person turned it off). */
  askFirst: boolean;
  /** With askFirst on, devices whose safety code was compared still arrive without asking. */
  autoAcceptVerified: boolean;
  verified: readonly string[];
  /** This session: device keys that replaced a checked key. Never taken without asking. */
  keyChanged: Readonly<Record<string, string>>;
}

/** What the saved contact (if any) says about the sender. */
export type AcceptContact = Pick<Contact, 'source' | 'alwaysAccept'>;

/**
 * Owner decision: ask first for everyone except your own linked devices and people you chose
 * "Always accept from". A file from device `from` is taken at once (true) or asked about (false).
 */
export function takesAtOnce(prefs: AcceptPrefs, from: string, contact: AcceptContact | undefined): boolean {
  if (!prefs.askFirst) return true;
  // A key that replaced a checked one is held until checked again, whatever was saved for it.
  if (prefs.keyChanged[from]) return false;
  if (contact && autoAccepts(contact)) return true;
  return prefs.autoAcceptVerified && prefs.verified.includes(from);
}

/** The saved contact for `key`, or undefined when there is none or the contacts can't be read. */
export async function contactFor(key: string): Promise<AcceptContact | undefined> {
  try {
    // The contacts database opens on first use, so a room with nobody saved never touches it.
    const { getContact } = await import('../lib/contacts.ts');
    return await getContact(key);
  } catch {
    return undefined;
  }
}
