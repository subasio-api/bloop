import type { Kind } from './env.ts';

export interface Device { key: string; name: string; kind: Kind }
export interface Group { id: string; name: string; members: string[] }
export type Renames = Record<string, string>;
export interface Card { id: string; name: string; color: string; devices: Device[]; group?: Group }

export const PALETTE = ['#8b5cf6', '#ff5e6c', '#a3e635', '#22d3ee', '#fbbf24', '#f472b6', '#60a5fa', '#34d399'];

export function colorFor(key: string): string {
  let h = 0;
  for (const c of key) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return PALETTE[h % PALETTE.length];
}

export const deviceName = (d: Device, renames: Renames) => renames[d.key] ?? d.name;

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
    if (!used.has(d.key)) cards.push({ id: d.key, name: deviceName(d, renames), color: colorFor(d.key), devices: [d] });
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
  const cleaned = rest.map((g) => ({ ...g, members: g.members.filter((k) => !members.includes(k)) })).filter((g) => g.members.length > 1);
  return [...cleaned, { id, name: onto.name, members }];
}

export const split = (groups: Group[], id: string) => groups.filter((g) => g.id !== id);

export function rename(groups: Group[], renames: Renames, card: Card, name: string): [Group[], Renames] {
  if (card.group) return [groups.map((g) => (g.id === card.group!.id ? { ...g, name } : g)), renames];
  return [groups, { ...renames, [card.devices[0].key]: name }];
}
