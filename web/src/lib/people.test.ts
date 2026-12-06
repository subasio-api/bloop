import { describe, expect, it } from 'vitest';
import { buildCards, merge, rename, split, type Device } from './people.ts';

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
  it('renames a single device and splits a group', () => {
    const [a, b] = buildCards([mac, phone], [], {});
    const [, renames] = rename([], {}, a, 'Work Mac');
    expect(buildCards([mac], [], renames)[0].name).toBe('Work Mac');
    const groups = merge([], b, a);
    expect(buildCards([mac, phone], split(groups, groups[0].id), {})).toHaveLength(2);
  });
});
