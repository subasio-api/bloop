import { logFailure, type FailDetail } from './lib/debugInfo.ts';
import { create } from 'zustand';
import { get, set } from 'idb-keyval';
import type { RoomCode } from '@bloop/shared';
import type { Kind } from './lib/env.ts';
import type { FruitToken } from './lib/fruit.ts';
import type { Device, Group, Renames } from './lib/people.ts';
import { cleanLayout, type Layout } from './lib/scene.ts';
import { cleanDecor, DEFAULT_DECOR, type Decor } from './lib/decor.ts';
import type { Game } from './lib/gameCtl.ts';
import type { NotifyLevel } from './lib/notify.ts';

export type Via = import('./lib/route.ts').Route;
export interface PeerView {
  id: string;
  state: 'verifying' | 'connecting' | 'connected';
  since: number;
  device?: Device;
  via?: Via;
  code?: FruitToken[];
  /** Six digits to read aloud, from the same hash as the fruits. */
  number?: string;
  /** Still not connected after 20 s. */
  stalled?: boolean;
  /** Joined (or still waiting for the host's OK): shown nowhere and talked to by nobody yet. */
  held?: boolean;
}
/** A device waiting for this device (the host) to let it into the room. */
export interface JoinRequest {
  id: string;
  key: string;
  name: string;
  kind: Kind;
}
export interface InboxItem {
  id: string;
  from: string;
  at: number;
  text?: string;
  /** Someone asked this device for a file. Grants no access; they only see what you choose to send. */
  ask?: { note: string };
  file?: {
    name: string;
    size: number;
    mime: string;
    store: string;
    received: number;
    status: 'offered' | 'receiving' | 'done' | 'bad';
    /** The receiver paused this file; the sender holds its chunks. */
    paused?: boolean;
  };
}
/** A send, receive or save that failed. Shown on the side it happened with a Retry button. */
export interface TransferError {
  id: string;
  dir: 'send' | 'receive' | 'save';
  name: string;
  /** Plain-language reason, already worded for the person reading it. */
  reason: string;
  retry: () => void;
  /** Raw error and the failed step, for the Details expander and Copy debug info. */
  detail?: FailDetail;
}
export interface ChatMsg {
  id: string;
  from: string;
  body: string;
  at: number;
}

export type RoomError =
  | 'no-room'
  | 'taken'
  | 'locked'
  | 'room-locked'
  | 'full'
  | 'kicked'
  | 'idle'
  | 'denied'
  | 'rate-limited'
  | 'wrong-code'
  | 'offline'
  | 'tampered'
  | 'unsupported';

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
  transferErrors: TransferError[];
  /** Device keys that just said hi, for the join popup. */
  joined: string[];
  /** Every device seen this session, so names survive after it leaves. */
  known: Record<string, Device>;
  groups: Group[];
  renames: Renames;
  /** Devices unticked as send targets. Everyone else present is selected, including new arrivals. */
  excluded: string[];
  /** Where each person floats in the room scene, by their first device key. Saved on this device only. */
  layout: Layout;
  /** Device keys whose safety code this person confirmed matches. Saved on this device only. */
  verified: string[];
  /** The name each verified device had when it was verified. A new key under the same name means its key changed. */
  verifiedNames: Record<string, string>;
  /** This session: new device key -> the verified key it seems to replace. Nothing is sent to or accepted from these. */
  keyChanged: Record<string, string>;
  /** This device's own room style: shown (and sent to everyone) whenever this device hosts. Saved on this device only. */
  decor: Decor;
  /** The style the host sent us. Only used while we are not the host. */
  roomDecor?: Decor;
  /** Show the room plain: no wallpaper animation and no stickers. Saved on this device only. */
  reduceDecor: boolean;
  /** Never use a relay: if no direct path exists the connection is refused. Saved on this device only. */
  directOnly: boolean;
  /** Show incoming files by name and size and wait for Accept (off by default; switch in Settings). Saved on this device only. */
  askFirst: boolean;
  /** With askFirst on, files from my verified devices still arrive without asking. */
  autoAcceptVerified: boolean;
  /** Your name and this device's name as typed in Settings ('' = not set). Sent, encrypted, to your room only. */
  userName: string;
  deviceName: string;
  /** What may notify you. Saved on this device only. */
  notifyLevel: NotifyLevel;
  /** System notifications say only "You have a bloop!". Saved on this device only. */
  discreet: boolean;
  /** The in-app "someone sent you something" popup. `tab` is where to find it on a phone. */
  toast?: { id: number; text: string; tab: 'files' | 'chat' };
  /** The decorate panel is open. */
  decorating: boolean;
  /** The minigame being played or offered right now, if any. */
  game?: Game;
  /** The games menu is open. */
  gaming: boolean;
  /** This device created the room, so it can lock it. */
  host: boolean;
  /** The room refuses new devices. */
  locked: boolean;
  /** This device joined and is waiting for the host to let it in. */
  waiting: boolean;
  /** While waiting: the host's name, once they have said hello. */
  hostName?: string;
  /** Host only: devices waiting to be let in. */
  joinRequests: JoinRequest[];
  /** A plain-language warning to show above the room (for example after a code mismatch). */
  warning?: string;
  prefsLoaded: boolean;
  /** The first-launch introduction was finished or skipped. Saved on this device only. */
  onboarded: boolean;
  /** Something was sent since the app opened: the first-visit hint has done its job. */
  sentOnce: boolean;
}

export const useBloop = create<State>(() => ({
  status: 'idle',
  sentOnce: false,
  peers: {},
  inbox: [],
  chat: [],
  typing: {},
  sending: {},
  transferErrors: [],
  joined: [],
  known: {},
  groups: [],
  renames: {},
  excluded: [],
  layout: {},
  verified: [],
  verifiedNames: {},
  keyChanged: {},
  decor: DEFAULT_DECOR,
  reduceDecor: false,
  directOnly: false,
  askFirst: false,
  autoAcceptVerified: true,
  userName: '',
  deviceName: '',
  notifyLevel: 'limited',
  discreet: true,
  decorating: false,
  gaming: false,
  host: false,
  locked: false,
  waiting: false,
  joinRequests: [],
  prefsLoaded: false,
  onboarded: false,
}));

export const patch = useBloop.setState;

export function patchPeer(id: string, p: Partial<PeerView>) {
  useBloop.setState((s) => ({
    peers: {
      ...s.peers,
      [id]: { ...(s.peers[id] ?? { id, state: 'verifying', since: Date.now() }), ...p },
    },
  }));
}

export function removePeer(id: string) {
  useBloop.setState((s) => {
    const { [id]: _, ...rest } = s.peers;
    return { peers: rest };
  });
}

export function addTransferError(e: TransferError) {
  if (e.detail) logFailure(e.name, e.detail);
  useBloop.setState((s) => ({
    transferErrors: [...s.transferErrors.filter((x) => !(x.id === e.id && x.dir === e.dir)), e],
  }));
}

export function clearTransferError(id: string, dir: TransferError['dir']) {
  useBloop.setState((s) => ({
    transferErrors: s.transferErrors.filter((x) => !(x.id === id && x.dir === dir)),
  }));
}

export function updateInbox(id: string, f: (i: InboxItem) => InboxItem) {
  useBloop.setState((s) => ({ inbox: s.inbox.map((i) => (i.id === id ? f(i) : i)) }));
}

/** The person confirmed this device's safety code. Remembered with its name so a changed key can be spotted. */
export function markVerified(key: string, name: string) {
  useBloop.setState((s) => ({
    verified: [...new Set([...s.verified, key])],
    verifiedNames: { ...s.verifiedNames, [key]: name },
  }));
}

/** After checking the new safety code: trust the new key and forget the old one. */
export function trustNewKey(newKey: string, name: string) {
  useBloop.setState((s) => {
    const old = s.keyChanged[newKey];
    const { [newKey]: _, ...keyChanged } = s.keyChanged;
    const { [old]: __, ...verifiedNames } = s.verifiedNames;
    return {
      keyChanged,
      verified: [...new Set([...s.verified.filter((k) => k !== old), newKey])],
      verifiedNames: { ...verifiedNames, [newKey]: name },
      warning: undefined,
    };
  });
}

const PREF_KEYS = [
  'groups',
  'renames',
  'excluded',
  'layout',
  'verified',
  'verifiedNames',
  'decor',
  'reduceDecor',
  'directOnly',
  'askFirst',
  'autoAcceptVerified',
  'notifyLevel',
  'discreet',
  'userName',
  'deviceName',
  'onboarded',
] as const;
type PrefKey = (typeof PREF_KEYS)[number];
const LS_PREFIX = 'bloop-pref:';

/** "Reduce effects": CSS (index.css) calms every animation and transition when data-reduce is set on <html>. */
function applyReduce(on: boolean) {
  document.documentElement.dataset.reduce = on ? 'true' : 'false';
}

function readBackup(key: PrefKey): unknown {
  try {
    const raw = localStorage.getItem(LS_PREFIX + key);
    return raw === null ? undefined : JSON.parse(raw);
  } catch {
    return undefined;
  }
}

/** Writes go to IndexedDB strictly in order, one at a time, always with the latest value. */
let queue: Promise<unknown> = Promise.resolve();
const dirty = new Set<PrefKey>();

function flushPrefs(): Promise<unknown> {
  for (const key of [...dirty]) {
    dirty.delete(key);
    queue = queue.then(() => set(key, useBloop.getState()[key])).catch(() => {});
  }
  return queue;
}

/**
 * Renames, merges and the send selection stay on this device only.
 * State updates first. A synchronous localStorage copy is written at once, so a reload
 * right after an edit can't lose it; IndexedDB follows through the ordered queue.
 */
export async function loadPrefs() {
  const idb = await Promise.all(PREF_KEYS.map((k) => get(k).catch(() => undefined)));
  // The localStorage copy is written synchronously on every change, so when present it is at least as new as IndexedDB.
  const [
    groups,
    renames,
    excluded,
    layout,
    verified,
    verifiedNames,
    decor,
    reduceDecor,
    directOnly,
    askFirst,
    autoAcceptVerified,
    notifyLevel,
    discreet,
    userName,
    deviceName,
    onboarded,
  ] = PREF_KEYS.map((k, i) => readBackup(k) ?? idb[i]) as [
    Group[]?,
    Renames?,
    string[]?,
    Layout?,
    string[]?,
    Record<string, string>?,
    unknown?,
    boolean?,
    boolean?,
    boolean?,
    boolean?,
    unknown?,
    boolean?,
    unknown?,
    unknown?,
    boolean?,
  ];
  useBloop.setState({
    groups: groups ?? [],
    renames: renames ?? {},
    excluded: excluded ?? [],
    layout: cleanLayout(layout),
    verified: verified ?? [],
    verifiedNames: verifiedNames ?? {},
    decor: cleanDecor(decor),
    reduceDecor: reduceDecor === true,
    directOnly: directOnly === true,
    askFirst: askFirst === true,
    autoAcceptVerified: autoAcceptVerified !== false,
    notifyLevel: notifyLevel === 'all' || notifyLevel === 'none' ? notifyLevel : 'limited',
    discreet: discreet !== false,
    userName: typeof userName === 'string' ? userName.slice(0, 40) : '',
    deviceName: typeof deviceName === 'string' ? deviceName.slice(0, 40) : '',
    onboarded: onboarded === true,
    prefsLoaded: true,
  });
  applyReduce(useBloop.getState().reduceDecor);
  useBloop.subscribe((s, prev) => {
    if (s.reduceDecor !== prev.reduceDecor) applyReduce(s.reduceDecor);
    for (const key of PREF_KEYS) {
      if (s[key] === prev[key]) continue;
      try {
        localStorage.setItem(LS_PREFIX + key, JSON.stringify(s[key]));
      } catch {
        // Storage full or blocked: drop the stale copy so IndexedDB (which gets the new value) wins on load.
        try {
          localStorage.removeItem(LS_PREFIX + key);
        } catch {
          /* blocked entirely */
        }
      }
      dirty.add(key);
    }
    void flushPrefs();
  });
  addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') void flushPrefs();
  });
  addEventListener('pagehide', () => void flushPrefs());
}
