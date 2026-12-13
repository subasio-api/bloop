import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Contact } from './contacts.ts';
import type { ContactForApp, DesktopPeople } from '../platform/desktopContacts.ts';
import { fakeIdb } from './fakeIdb.test-helper.ts';

const person = (key: string, extra: Partial<Contact> = {}): Contact => ({
  key,
  name: key,
  pairSecret: new Uint8Array(32).fill(0xab),
  verified: false,
  added: 1,
  source: 'paired',
  ...extra,
});

function fakeApp() {
  const synced: { me: string; contacts: ContactForApp[] }[] = [];
  const api: DesktopPeople = {
    sync: vi.fn(async (me: string, contacts: ContactForApp[]) => void synced.push({ me, contacts })),
    setHideTor: vi.fn(async () => {}),
    homeRelay: vi.fn(),
    makeCapsule: vi.fn(),
    openCapsule: vi.fn(),
    openPendingCapsule: vi.fn(async () => null),
    onCapsuleFile: vi.fn(() => () => {}),
    sealRecord: vi.fn(async () => null),
  };
  return { api, synced };
}

describe('the desktop app is told who your people are', () => {
  const stored = new Map<string, unknown>();
  beforeEach(() => {
    stored.clear();
    vi.resetModules();
    vi.doMock('idb-keyval', () => fakeIdb(stored));
    vi.doMock('./identity.ts', () => ({ identity: async () => ({ key: 'me-key', secret: new Uint8Array(32) }) }));
  });

  it('hands over every contact with its trust, now and after each change', async () => {
    const { addContact, setTrusted, removeContact } = await import('./contacts.ts');
    const { startContactSync, contactFor } = await import('./contactSync.ts');
    await addContact(person('alice', { trusted: true }));
    await addContact(person('bob'));
    await addContact(person('mine', { source: 'linked' }));
    const { api, synced } = fakeApp();
    const stop = startContactSync(api);
    await vi.waitFor(() => expect(synced.length).toBe(1));
    const sorted = (list: ContactForApp[]) => [...list].sort((x, y) => x.key.localeCompare(y.key));
    expect(synced[0].me).toBe('me-key');
    expect(sorted(synced[0].contacts)).toEqual([
      { key: 'alice', trusted: true, pairSecret: 'ab'.repeat(32) },
      { key: 'bob', trusted: false, pairSecret: 'ab'.repeat(32) },
      { key: 'mine', trusted: true, pairSecret: 'ab'.repeat(32) },
    ]);
    // Only your people are named to the app: someone else in a room is not a contact.
    expect(contactFor('bob')).toBe('bob');
    expect(contactFor('stranger')).toBeUndefined();
    expect(contactFor(undefined)).toBeUndefined();

    await setTrusted('alice', false);
    await vi.waitFor(() => expect(synced.at(-1)!.contacts.find((c) => c.key === 'alice')?.trusted).toBe(false));
    await removeContact('bob');
    await vi.waitFor(() => expect(synced.at(-1)!.contacts.map((c) => c.key)).not.toContain('bob'));
    expect(contactFor('bob')).toBeUndefined();
    stop();
  });
});
