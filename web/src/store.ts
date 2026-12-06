import { create } from 'zustand';
import { get, set } from 'idb-keyval';
import type { RoomCode } from '@bloop/shared';
import type { Kind } from './lib/env.ts';
import type { Device, Group, Renames } from './lib/people.ts';

export type Via = 'direct' | 'relay';
export interface PeerView {
  id: string;
  state: 'verifying' | 'connecting' | 'connected';
  since: number;
  device?: Device;
  via?: Via;
  emojis?: string[];
}
export interface InboxItem {
  id: string;
  from: string;
  at: number;
  text?: string;
  file?: { name: string; size: number; mime: string; store: string; received: number; status: 'receiving' | 'done' | 'bad' };
}
export interface ChatMsg { id: string; from: string; body: string; at: number }

export type RoomError = 'no-room' | 'taken' | 'locked' | 'full' | 'kicked' | 'idle' | 'wrong-code' | 'offline' | 'tampered';

interface State {
  code?: RoomCode;
  status: 'idle' | 'connecting' | 'open' | 'error';
  error?: RoomError;
  me?: { key: string; name: string; kind: Kind };
  peers: Record<string, PeerView>;
  inbox: InboxItem[];
  chat: ChatMsg[];
  typing: Record<string, number>;
  /** deviceKey -> fraction of the file currently being sent to it. */
  sending: Record<string, number>;
  /** Device keys that just said hi, for the join popup. */
  joined: string[];
  /** Every device seen this session, so names survive after it leaves. */
  known: Record<string, Device>;
  groups: Group[];
  renames: Renames;
  /** Devices unticked as send targets. Everyone else present is selected, including new arrivals. */
  excluded: string[];
  prefsLoaded: boolean;
}

export const useBloop = create<State>(() => ({
  status: 'idle',
  peers: {},
  inbox: [],
  chat: [],
  typing: {},
  sending: {},
  joined: [],
  known: {},
  groups: [],
  renames: {},
  excluded: [],
  prefsLoaded: false,
}));

export const patch = useBloop.setState;

export function patchPeer(id: string, p: Partial<PeerView>) {
  useBloop.setState((s) => ({ peers: { ...s.peers, [id]: { ...(s.peers[id] ?? { id, state: 'verifying', since: Date.now() }), ...p } } }));
}

export function removePeer(id: string) {
  useBloop.setState((s) => {
    const { [id]: _, ...rest } = s.peers;
    return { peers: rest };
  });
}

export function updateInbox(id: string, f: (i: InboxItem) => InboxItem) {
  useBloop.setState((s) => ({ inbox: s.inbox.map((i) => (i.id === id ? f(i) : i)) }));
}

/** Renames, merges and the send selection stay on this device only. */
export async function loadPrefs() {
  const [groups, renames, excluded] = await Promise.all([get('groups'), get('renames'), get('excluded')]);
  useBloop.setState({ groups: groups ?? [], renames: renames ?? {}, excluded: excluded ?? [], prefsLoaded: true });
  useBloop.subscribe((s, prev) => {
    if (s.groups !== prev.groups) set('groups', s.groups);
    if (s.renames !== prev.renames) set('renames', s.renames);
    if (s.excluded !== prev.excluded) set('excluded', s.excluded);
  });
}
