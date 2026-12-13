import { get, set } from 'idb-keyval';
import { create } from 'zustand';
import { personName } from './people.ts';
import { ended, useSent, type SentState } from '../transfer/sentLog.ts';
import { useBloop, type InboxItem } from '../store.ts';

/** One finished transfer, kept on this device only until it is cleared: names and sizes, never content. */
export interface HistoryEntry {
  /** Unique: a received file's id, or a sent file's id and the device it went to. */
  id: string;
  dir: 'in' | 'out';
  name: string;
  size: number;
  /** Who it came from or went to, as named on this device then. */
  who: string;
  at: number;
}

export const HISTORY_MAX = 200;
const KEY = 'transferHistory';

/** Adds an entry on top (newest first), once, keeping at most `max`. */
export function addEntry(list: HistoryEntry[], e: HistoryEntry, max = HISTORY_MAX): HistoryEntry[] {
  if (list.some((x) => x.id === e.id)) return list;
  return [e, ...list].slice(0, max);
}

export const useHistory = create<{ items: HistoryEntry[] }>(() => ({ items: [] }));

const clean = (v: unknown): HistoryEntry[] =>
  Array.isArray(v)
    ? v
        .filter(
          (x): x is HistoryEntry =>
            !!x && typeof x.id === 'string' && typeof x.name === 'string' && typeof x.size === 'number' && typeof x.at === 'number',
        )
        .slice(0, HISTORY_MAX)
    : [];

let writes: Promise<unknown> = Promise.resolve();
const save = () => {
  const items = useHistory.getState().items;
  writes = writes.then(() => set(KEY, items)).catch((e) => console.warn('bloop: could not keep history', e));
  return writes;
};

const whoIs = (key: string): string => {
  const { known, renames, groups } = useBloop.getState();
  const g = groups.find((x) => x.members.includes(key));
  if (g) return g.name;
  const d = known[key];
  return d ? personName(d, renames) : 'Someone';
};

function record(e: HistoryEntry) {
  if (!useBloop.getState().keepHistory) return;
  const next = addEntry(useHistory.getState().items, e);
  if (next === useHistory.getState().items) return;
  useHistory.setState({ items: next });
  void save();
}

const arrived = (i: InboxItem) => i.file?.status === 'done';

let started = false;

/** Loads the saved list and starts adding every file that finishes arriving or being delivered. */
export async function startHistory(): Promise<void> {
  if (started) return;
  started = true;
  useHistory.setState({ items: clean(await get(KEY).catch(() => undefined)) });
  useBloop.subscribe((s, prev) => {
    if (s.inbox === prev.inbox) return;
    const before = new Set(prev.inbox.filter(arrived).map((i) => i.id));
    for (const i of s.inbox)
      if (arrived(i) && !before.has(i.id))
        record({ id: `in:${i.id}`, dir: 'in', name: i.file!.name, size: i.file!.size, who: whoIs(i.from), at: Date.now() });
  });
  const delivered = (st?: SentState) => st !== undefined && ended(st) && st !== 'declined' && st !== 'failed';
  useSent.subscribe((s, prev) => {
    if (s.items === prev.items) return;
    const was = new Map(prev.items.map((i) => [i.id, i]));
    for (const i of s.items)
      for (const [key, st] of Object.entries(i.to))
        if (delivered(st) && !delivered(was.get(i.id)?.to[key]))
          record({ id: `out:${i.id}:${key}`, dir: 'out', name: i.name, size: i.size, who: whoIs(key), at: Date.now() });
  });
}

/** Forgets every entry, here and on disk. */
export async function clearTransferHistory(): Promise<void> {
  useHistory.setState({ items: [] });
  await save();
}
