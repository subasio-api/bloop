import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Contact } from './contacts.ts';
import {
  isTrusted,
  shouldSuggestTrust,
  SUGGEST_AFTER,
  withExchange,
  withSuggestionDismissed,
  withTrust,
} from './trust.ts';

const sam = (extra: Partial<Contact> = {}): Contact => ({
  key: 'aa',
  name: 'Sam',
  pairSecret: new Uint8Array(32),
  verified: true,
  added: 1,
  ...extra,
});

const exchanged = (n: number) => Array.from({ length: n }).reduce<Contact>((c) => withExchange(c), sam());

describe('trust rules', () => {
  it('a new contact is not trusted', () => expect(isTrusted(sam())).toBe(false));

  it('one tap trusts, and removing trust undoes it', () => {
    const on = withTrust(sam(), true);
    expect(isTrusted(on)).toBe(true);
    expect(isTrusted(withTrust(on, false))).toBe(false);
  });

  it('suggests trust only after repeated exchanges', () => {
    expect(shouldSuggestTrust(exchanged(SUGGEST_AFTER - 1))).toBe(false);
    expect(shouldSuggestTrust(exchanged(SUGGEST_AFTER))).toBe(true);
  });

  it('never suggests to someone already trusted, and never trusts on its own', () => {
    const c = exchanged(SUGGEST_AFTER * 3);
    expect(isTrusted(c)).toBe(false);
    expect(shouldSuggestTrust(withTrust(c, true))).toBe(false);
  });

  it('stops suggesting once turned down', () => {
    expect(shouldSuggestTrust(withSuggestionDismissed(exchanged(SUGGEST_AFTER)))).toBe(false);
  });

  it('removing trust does not bring the suggestion straight back', () => {
    const removed = withTrust(withTrust(exchanged(SUGGEST_AFTER), true), false);
    expect(shouldSuggestTrust(removed)).toBe(false);
  });

  it('contacts saved before trust existed count as not trusted with no exchanges', () => {
    expect(isTrusted(sam())).toBe(false);
    expect(withExchange(sam()).exchanges).toBe(1);
  });
});

describe('saved trust', () => {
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

  it('removing trust is written before the call returns', async () => {
    const { saveContact, setTrusted, getContact } = await import('./contacts.ts');
    await saveContact(sam({ trusted: true }));
    await setTrusted('aa', false);
    expect(stored.get('aa')).toMatchObject({ trusted: false, suggestionDismissed: true });
    expect((await getContact('aa'))?.trusted).toBe(false);
  });

  it('counts exchanges, remembers a dismissed suggestion, and never creates a contact', async () => {
    const { saveContact, noteExchange, dismissTrustSuggestion, setTrusted } = await import('./contacts.ts');
    await saveContact(sam());
    await Promise.all([noteExchange('aa'), noteExchange('aa'), noteExchange('aa')]);
    expect(stored.get('aa')).toMatchObject({ exchanges: 3 });
    await dismissTrustSuggestion('aa');
    expect(stored.get('aa')).toMatchObject({ suggestionDismissed: true });
    await setTrusted('nobody', true);
    await noteExchange('nobody');
    expect(stored.has('nobody')).toBe(false);
  });
});
