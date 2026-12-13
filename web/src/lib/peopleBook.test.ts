import { describe, expect, it } from 'vitest';
import type { Contact } from './contacts.ts';
import { autoAccepts, peopleBook, tierOf } from './peopleBook.ts';
import { withTrust } from './trust.ts';

const person = (key: string, name: string, more: Partial<Contact> = {}): Contact => ({
  key,
  name,
  pairSecret: new Uint8Array(32),
  verified: false,
  added: 1,
  ...more,
});

describe('the people book', () => {
  it('pins your own linked devices above everyone else, then sorts by name', () => {
    const list = peopleBook([
      person('c', 'zoe'),
      person('b', 'Bea', { source: 'room' }),
      person('l2', 'Laptop', { source: 'linked' }),
      person('a', 'adam', { source: 'paired' }),
      person('l1', 'Desktop', { source: 'linked' }),
    ]);
    expect(list.map((p) => p.name)).toEqual(['Desktop', 'Laptop', 'adam', 'Bea', 'zoe']);
    expect(list.map((p) => p.linked)).toEqual([true, true, false, false, false]);
  });

  it('starts everyone else shielded and asked first; linked devices are direct and auto-accepted', () => {
    const [linked, stranger] = peopleBook([person('l', 'Laptop', { source: 'linked' }), person('s', 'Sam')]);
    expect(linked).toMatchObject({ tier: 'direct', autoAccept: true });
    expect(stranger).toMatchObject({ tier: 'shielded', autoAccept: false });
  });

  it('keeps the privacy tier and auto-accept apart: changing one never changes the other', () => {
    const sam = person('s', 'Sam');
    const trusted = withTrust(sam, true);
    expect([tierOf(trusted), autoAccepts(trusted)]).toEqual(['direct', false]);
    const accepted = { ...sam, alwaysAccept: true };
    expect([tierOf(accepted), autoAccepts(accepted)]).toEqual(['shielded', true]);
    const both = withTrust(accepted, true);
    expect([tierOf(both), autoAccepts(both)]).toEqual(['direct', true]);
    const untrustedAgain = withTrust(both, false);
    expect([tierOf(untrustedAgain), autoAccepts(untrustedAgain)]).toEqual(['shielded', true]);
  });

  it('reads old contacts saved before sources and tiers existed as paired, shielded, asked first', () => {
    const [old] = peopleBook([person('o', 'Old')]);
    expect(old).toMatchObject({ linked: false, tier: 'shielded', autoAccept: false });
  });
});
