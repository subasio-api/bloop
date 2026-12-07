import { describe, expect, it } from 'vitest';
import { linkDevices, parseLinkCode } from './people.ts';

describe('link my device', () => {
  const k = 'a'.repeat(64);
  const n = 'b'.repeat(32);
  it('parses only well-formed codes', () => {
    expect(parseLinkCode(`bloop-link:${k}.${n}`)).toEqual({ key: k, nonce: n });
    expect(parseLinkCode('tiger-42-moon')).toBeUndefined();
    expect(parseLinkCode(`bloop-link:${k}.short`)).toBeUndefined();
  });
  it('merges two devices as You and absorbs an existing group', () => {
    const g = linkDevices([], 'a', 'b');
    expect(g).toHaveLength(1);
    expect(g[0].name).toBe('You');
    const g2 = linkDevices(g, 'b', 'c');
    expect(g2).toHaveLength(1);
    expect(g2[0].members.sort()).toEqual(['a', 'b', 'c']);
  });
});
import {
  buildCards,
  effectiveExcluded,
  setSelected,
  merge,
  moveDevice,
  rename,
  split,
  splitOut,
  type Device,
  type Group,
} from './people.ts';

const mac: Device = { key: 'k-mac', name: 'Mac', kind: 'mac' };
const phone: Device = { key: 'k-phone', name: 'iPhone', kind: 'iphone' };
const pc: Device = { key: 'k-pc', name: 'Windows PC', kind: 'windows' };

describe('people', () => {
  it('shows one card per device by default', () => {
    expect(buildCards([mac, phone], [], {}).map((c) => c.name)).toEqual(['Mac', 'iPhone']);
  });
  it('merges two devices into one named person, then renames it', () => {
    const [a, b] = buildCards([mac, phone], [], {});
    let groups = merge([], b, a);
    let cards = buildCards([mac, phone], groups, {});
    expect(cards).toHaveLength(1);
    expect(cards[0].devices.map((d) => d.key).sort()).toEqual(['k-mac', 'k-phone']);
    [groups] = rename(groups, {}, cards[0], 'Maya');
    cards = buildCards([mac, phone, pc], groups, {});
    expect(cards.map((c) => c.name)).toEqual(['Maya', 'Windows PC']);
  });
  it('keeps the person when only one of their devices is here', () => {
    const [a, b] = buildCards([mac, phone], [], {});
    const groups = merge([], b, a);
    expect(buildCards([phone], groups, {})[0].group).toBeDefined();
  });
  it('moves a device out of its old person when merged elsewhere', () => {
    const [a, b, c] = buildCards([mac, phone, pc], [], {});
    let groups = merge([], b, a);
    const maya = buildCards([mac, phone, pc], groups, {}).find((x) => x.group)!;
    groups = merge(groups, c, maya);
    expect(groups).toHaveLength(1);
    expect(groups[0].members).toHaveLength(3);
    expect(c.id).toBe('k-pc');
  });
  it('moves one device onto another person, and drags it back out', () => {
    const [a, b, c] = buildCards([mac, phone, pc], [], {});
    let groups = moveDevice([], c.id, a);
    expect(groups[0].members.sort()).toEqual(['k-mac', 'k-pc']);
    // Onto a third person: it leaves the first, whose group of one dissolves.
    const cards = buildCards([mac, phone, pc], groups, {});
    const phoneCard = cards.find((x) => x.id === b.id)!;
    groups = moveDevice(groups, 'k-pc', phoneCard);
    expect(groups).toHaveLength(1);
    expect(groups[0].members.sort()).toEqual(['k-pc', 'k-phone']);
    expect(buildCards([mac, phone, pc], splitOut(groups, 'k-pc'), {})).toHaveLength(3);
  });
  it('keeps a group of three together when one device leaves', () => {
    const groups: Group[] = [{ id: 'g', name: 'Maya', members: ['k-mac', 'k-phone', 'k-pc'] }];
    expect(splitOut(groups, 'k-pc')[0].members).toEqual(['k-mac', 'k-phone']);
  });
  it('renames a single device and splits a group', () => {
    const [a, b] = buildCards([mac, phone], [], {});
    const [, renames] = rename([], {}, a, 'Work Mac');
    expect(buildCards([mac], [], renames)[0].name).toBe('Work Mac');
    const groups = merge([], b, a);
    expect(buildCards([mac, phone], split(groups, groups[0].id), {})).toHaveLength(2);
  });
});

describe('recipient selection', () => {
  it('always selects a lone device, even if it was unticked', () => {
    expect(effectiveExcluded(['a'], ['a'])).toEqual([]);
    expect(effectiveExcluded(['a', 'b'], ['a'])).toEqual(['a']);
  });
  it('sets and clears selection without duplicates', () => {
    const off = setSelected([], ['a', 'b'], false);
    expect(setSelected(off, ['a'], false).sort()).toEqual(['a', 'b']);
    expect(setSelected(off, ['a'], true)).toEqual(['b']);
  });
});
