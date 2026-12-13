import { bytesToHex } from '@noble/hashes/utils.js';
import type { ContactForApp, DesktopPeople } from '../platform/desktopContacts.ts';
import { useBloop } from '../store.ts';
import { listContacts, onContactsChange, type Contact } from './contacts.ts';
import { identity } from './identity.ts';
import { tierOf } from './peopleBook.ts';

/**
 * Keeps the desktop app's Rust side told who your people are (item 10). It decides from this which
 * endpoint deals with each of them: a contact who is not Trusted is only ever reached over Tor
 * from the shielded endpoint, so the webview never makes that choice itself. Your own linked
 * devices count as Trusted.
 */

let saved = new Set<string>();

/** `key` if it is one of your people (so the app applies their trust), else undefined. */
export const contactFor = (key: string | undefined): string | undefined =>
  key !== undefined && saved.has(key) ? key : undefined;

export const forApp = (c: Contact): ContactForApp => ({
  key: c.key,
  // The app's endpoint choice follows the privacy tier: only a `direct` person is trusted with it.
  trusted: tierOf(c) === 'direct',
  pairSecret: bytesToHex(c.pairSecret),
});

/** Desktop app, at start: hands over your people, and "Always hide Tor use" now and on every change. */
export function startDesktopPeople(api: DesktopPeople): void {
  const handedOver = new Promise<void>((done) => startContactSync(api, done));
  void import('../platform/capsuleLaunch.ts').then((m) => m.startCapsuleLaunch(api, handedOver));
  const hide = (on: boolean) => void api.setHideTor(on).catch(() => {});
  if (useBloop.getState().prefsLoaded) hide(useBloop.getState().hideTorUse);
  useBloop.subscribe((s, prev) => {
    if (s.prefsLoaded && (s.hideTorUse !== prev.hideTorUse || !prev.prefsLoaded)) hide(s.hideTorUse);
  });
}

/** Hands the list over now and after every change (`handedOver` is called after each). Returns a function that stops it. */
export function startContactSync(api: DesktopPeople, handedOver?: () => void): () => void {
  let latest = Promise.resolve();
  const push = async () => {
    const [me, list] = await Promise.all([identity(), listContacts()]);
    // Known here first: until the app has the list too, it treats them as not Trusted (Tor only).
    saved = new Set(list.map((c) => c.key));
    await api.sync(me.key, list.map(forApp));
    handedOver?.();
  };
  // One after another, so an older list never lands after a newer one.
  const run = () => {
    latest = latest
      .then(push)
      .catch((e) => console.info('bloop: your people were not handed to the app:', String(e)));
  };
  run();
  return onContactsChange(run);
}
