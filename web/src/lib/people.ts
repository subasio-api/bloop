import type { Kind } from '../platform/device.ts';

export interface Device {
  key: string;
  name: string;
  kind: Kind;
  /** The name of the person using it, if they set one (Settings, "Your name"). */
  owner?: string;
}
export interface Group {
  id: string;
  name: string;
  members: string[];
}
export type Renames = Record<string, string>;
export interface Card {
  id: string;
  name: string;
  color: string;
  devices: Device[];
  group?: Group;
}

/** Accent names; the actual colours come from the theme (--c-*), so they adapt to light and dark. */
export const PALETTE = ['violet', 'pink', 'coral', 'sunny', 'lime', 'cyan', 'mint'] as const;

/** A CSS colour for this device key. Use `tint()` for translucent versions. */
export function colorFor(key: string): string {
  let h = 0;
  for (const c of key) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return `var(--c-${PALETTE[h % PALETTE.length]})`;
}

/** The text colour that is readable on `colorFor`'s colour. */
export const onColor = (color: string) => color.replace('--c-', '--on-');

/** `color` mixed into `base` at `pct`%, scaled by the theme's --k so dark tints stay soft enough for light text. */
export const tint = (color: string, pct: number, base = 'var(--card)') =>
  `color-mix(in srgb, ${color} calc(${pct}% * var(--k)), ${base})`;

/** With exactly one other device here there is nothing to choose, so it is always selected. */
export const effectiveExcluded = (present: string[], excluded: string[]): string[] =>
  present.length === 1 ? [] : excluded;

/** Select (on) or unselect (off) the given devices. */
export const setSelected = (excluded: string[], which: string[], on: boolean): string[] =>
  on ? excluded.filter((k) => !which.includes(k)) : [...new Set([...excluded, ...which])];

export const deviceName = (d: Device, renames: Renames) => renames[d.key] ?? d.name;

/** Who this is, in words: your nickname for them, else the name they gave, else their device's. */
export const personName = (d: Device, renames: Renames) => renames[d.key] ?? d.owner ?? d.name;

/** A name typed here or sent by another device: trimmed and short, or nothing. */
export const cleanName = (n: unknown): string | undefined =>
  (typeof n === 'string' && n.trim().slice(0, 40).trim()) || undefined;

/** "Sam’s iPhone" when they gave a name, otherwise just the device's. */
export const fullName = (d: { name: string; owner?: string }) =>
  d.owner ? `${d.owner}’s ${d.name}` : d.name;

/** Who sent something, in words: the merged person, else the (nick)named device. */
export function senderName(device: Device, groups: Group[], renames: Renames): string {
  const g = groups.find((x) => x.members.includes(device.key));
  if (!g) return personName(device, renames);
  // Your own linked device: "You sent you a file" would be nonsense.
  return g.name === 'You' ? `Your ${deviceName(device, renames)}` : g.name;
}

/** One card per group with someone present, then one per ungrouped present device. */
export function buildCards(present: Device[], groups: Group[], renames: Renames): Card[] {
  const used = new Set<string>();
  const cards: Card[] = [];
  for (const g of groups) {
    const devices = present.filter((d) => g.members.includes(d.key));
    if (!devices.length) continue;
    devices.forEach((d) => used.add(d.key));
    cards.push({ id: g.id, name: g.name, color: colorFor(g.members[0]), devices, group: g });
  }
  for (const d of present) {
    if (!used.has(d.key))
      cards.push({ id: d.key, name: personName(d, renames), color: colorFor(d.key), devices: [d] });
  }
  return cards;
}

const keysOf = (c: Card) => (c.group ? c.group.members : c.devices.map((d) => d.key));

/** Drop `from` onto `onto`: they become one person named after `onto`. */
export function merge(groups: Group[], from: Card, onto: Card): Group[] {
  const members = [...new Set([...keysOf(onto), ...keysOf(from)])];
  const rest = groups.filter((g) => g.id !== from.group?.id && g.id !== onto.group?.id);
  const id = onto.group?.id ?? crypto.randomUUID();
  // A device belongs to one person only.
  const cleaned = rest
    .map((g) => ({ ...g, members: g.members.filter((k) => !members.includes(k)) }))
    .filter((g) => g.members.length > 1);
  return [...cleaned, { id, name: onto.name, members }];
}

export const split = (groups: Group[], id: string) => groups.filter((g) => g.id !== id);

/** Move one device onto another person's desk: it leaves its old person and joins `onto`. */
export function moveDevice(groups: Group[], key: string, onto: Card): Group[] {
  const members = [...new Set([...keysOf(onto), key])];
  const id = onto.group?.id ?? crypto.randomUUID();
  const rest = groups
    .filter((g) => g.id !== onto.group?.id)
    .map((g) => ({ ...g, members: g.members.filter((k) => !members.includes(k)) }))
    .filter((g) => g.members.length > 1);
  return [...rest, { id, name: onto.name, members }];
}

/** Drag one device off onto the floor: it becomes its own person again (a group of one dissolves). */
export const splitOut = (groups: Group[], key: string): Group[] =>
  groups
    .map((g) => ({ ...g, members: g.members.filter((k) => k !== key) }))
    .filter((g) => g.members.length > 1);

/** Two of your own devices become one person called "You" (replacing any group either was in). */
export function linkDevices(groups: Group[], a: string, b: string): Group[] {
  const old = groups.find((g) => g.members.includes(a) || g.members.includes(b));
  const members = [...new Set([a, b, ...(old?.members ?? [])])];
  const rest = groups
    .filter((g) => !g.members.some((k) => members.includes(k)))
    .filter((g) => g.members.length > 1);
  return [...rest, { id: old?.id ?? crypto.randomUUID(), name: 'You', members }];
}

export const LINK_PREFIX = 'bloop-link:';

/** `bloop-link:<device key>.<one-time secret>`, or undefined if the text is not a link code. */
export function parseLinkCode(text: string): { key: string; nonce: string } | undefined {
  const m = /^bloop-link:([0-9a-f]{64})\.([0-9a-f]{32})$/.exec(text.trim());
  return m ? { key: m[1], nonce: m[2] } : undefined;
}

export function rename(
  groups: Group[],
  renames: Renames,
  card: Card,
  name: string,
): [Group[], Renames] {
  if (card.group)
    return [groups.map((g) => (g.id === card.group!.id ? { ...g, name } : g)), renames];
  return [groups, { ...renames, [card.devices[0].key]: name }];
}
