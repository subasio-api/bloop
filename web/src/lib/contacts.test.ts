import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Contact } from './contacts.ts';

const person = (extra: Partial<Contact> = {}): Contact => ({
  key: 'bb',
  name: 'Alex',
  pairSecret: new Uint8Array(32).fill(1),
  verified: false,
  added: 1,
  source: 'room',
  ...extra,
});

describe('saving someone you met or linked', () => {
  const stored = new Map<string, unknown>();
  beforeEach(() => {
    stored.clear();
    vi.resetModules();
    vi.doMock('idb-keyval', () => ({
      createStore: () => undefined,
      get: async (k: string) => stored.get(k),
      set: async (k: string, v: unknown) => void stored.set(k, v),
      del: async (k: string) => void stored.delete(k),
      values: async () => [...stored.values()],
    }));
  });

  it('saves a new contact once, and says whether it wrote anything', async () => {
    const { addContact, getContact } = await import('./contacts.ts');
    expect(await addContact(person())).toBe(true);
    expect(await getContact('bb')).toMatchObject({ name: 'Alex', source: 'room' });
    expect(await addContact(person({ name: 'Someone else' }))).toBe(false);
    expect(await getContact('bb')).toMatchObject({ name: 'Alex' });
  });

  it('a room save never replaces a paired contact’s secret, name or trust', async () => {
    const { addContact, saveContact, getContact } = await import('./contacts.ts');
    const paired = person({ source: 'paired', pairSecret: new Uint8Array(32).fill(9), name: 'Sam', verified: true });
    await saveContact({ ...paired, trusted: true });
    expect(await addContact(person())).toBe(false);
    expect(await getContact('bb')).toEqual({ ...paired, trusted: true });
  });

  it('linking marks an existing contact as your own device, keeping its pairing secret', async () => {
    const { addContact, saveContact, getContact } = await import('./contacts.ts');
    await saveContact(person({ source: 'paired', pairSecret: new Uint8Array(32).fill(9) }));
    expect(await addContact(person({ source: 'linked', verified: true, trusted: true }))).toBe(true);
    const c = await getContact('bb');
    expect(c).toMatchObject({ source: 'linked', verified: true, trusted: true });
    expect(c?.pairSecret).toEqual(new Uint8Array(32).fill(9));
    expect(await addContact(person({ source: 'linked', verified: true, trusted: true }))).toBe(false);
  });

  it('concurrent saves of the same person write one contact', async () => {
    const { addContact, listContacts } = await import('./contacts.ts');
    const done = await Promise.all([addContact(person()), addContact(person()), addContact(person())]);
    expect(done.filter(Boolean)).toHaveLength(1);
    expect(await listContacts()).toHaveLength(1);
  });

  it('tells listeners after every change, and stops when they unsubscribe', async () => {
    const { addContact, onContactsChange, removeContact, setTrusted } = await import('./contacts.ts');
    const seen = vi.fn();
    const off = onContactsChange(seen);
    await addContact(person());
    await setTrusted('bb', true);
    await removeContact('bb');
    expect(seen).toHaveBeenCalledTimes(3);
    off();
    await addContact(person());
    expect(seen).toHaveBeenCalledTimes(3);
  });
});
