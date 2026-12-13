import { create } from 'zustand';
import { isNative, type Outgoing } from './outgoing.ts';

/**
 * Where a sent file is for one device: waiting its turn, offered (waiting for Accept), on its way,
 * arrived whole, saved by the person there (their receipt), refused or cancelled, or failed.
 */
export type SentState = 'queued' | 'offered' | 'sending' | 'done' | 'saved' | 'declined' | 'failed';

/** A file this device sent this visit: kept in memory only, so "Send again" can reuse it. */
export interface SentItem {
  id: string;
  name: string;
  size: number;
  /** The folder it sits in, when it went as part of a folder. */
  folder?: string;
  /** Files picked together as a folder share this. */
  batch?: string;
  at: number;
  file: Outgoing;
  /** Its state for each device it went to, by device key. */
  to: Record<string, SentState>;
}

export const useSent = create<{ items: SentItem[] }>(() => ({ items: [] }));

const ENDED: readonly SentState[] = ['done', 'saved', 'declined', 'failed'];

/** Nothing more will happen to it for this device. */
export const ended = (s: SentState) => ENDED.includes(s);

/**
 * "Rename for this transfer" is possible until a device has accepted it: the name it gets is the
 * new one. A path the app picked goes app to app under its name on disk, so it keeps that.
 */
export const canRename = (i: SentItem) =>
  !isNative(i.file) && Object.values(i.to).every((s) => s === 'queued' || s === 'offered');

export function logSent(items: SentItem[]) {
  if (items.length) useSent.setState((s) => ({ items: [...items, ...s.items] }));
}

const edit = (id: string, f: (i: SentItem) => SentItem) =>
  useSent.setState((s) => {
    const at = s.items.findIndex((i) => i.id === id);
    if (at < 0) return s;
    const items = s.items.slice();
    items[at] = f(items[at]);
    return { items };
  });

/** A device's state for a file. A receipt ("saved") is never taken back by a later "done". */
export function setSent(id: string, key: string, state: SentState) {
  edit(id, (i) => {
    const was = i.to[key];
    if (!was || was === state || (was === 'saved' && state === 'done')) return i;
    return { ...i, to: { ...i.to, [key]: state } };
  });
}

export const renameSent = (id: string, name: string) => edit(id, (i) => ({ ...i, name }));

/** Takes files off the list (the files themselves are untouched). */
export function forgetSent(ids: ReadonlySet<string>) {
  useSent.setState((s) => ({ items: s.items.filter((i) => !ids.has(i.id)) }));
}
