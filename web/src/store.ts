import { logFailure, type FailDetail } from './lib/debugInfo.ts';
import { create } from 'zustand';
import type { RoomCode } from '@bloop/shared';
import type { Kind } from './platform/device.ts';
import type { FruitToken } from './lib/fruit.ts';
import type { Device, Group, Renames } from './lib/people.ts';
import type { Layout } from './lib/scene.ts';
import { DEFAULT_DECOR, type Decor } from './lib/decor.ts';
import type { Game } from './lib/gameCtl.ts';
import type { NotifyLevel } from './lib/notify.ts';

type Via = import('./lib/route.ts').Route;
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
    /** Coming app to app over iroh, straight to disk (nothing in `store`). */
    native?: boolean;
    /** Where it was saved on this computer, when it came app to app. */
    saved?: string;
    /** The folder it sits in (`Photos/2024`), when it came as part of a folder. */
    folder?: string;
    /** Shared by the files of one folder sent together: they are shown and saved as one. */
    batch?: string;
    /** A Drop bundle (two or more files sent together): its id and how many files it has. */
    bundle?: { id: string; count: number };
    /** The person saved it (the sender got a receipt); a rename no longer applies. */
    kept?: boolean;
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
interface ChatMsg {
  id: string;
  from: string;
  body: string;
  at: number;
}

export type RoomError =
  | 'no-room'
  | 'taken'
  /** Joining by the spoken code is paused (three word changes in ten minutes); links still work. */
  | 'paused'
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
  /** Where each person floats in the room scene, by their first device key. Saved on this device only. */
  layout: Layout;
  /** Devices unticked as send targets. Everyone else present is selected, including new arrivals. */
  excluded: string[];
  /** Saved people who are not here but were picked to get files when they arrive (this visit only). */
  later: string[];
  /** In a 1-on-1: the saved person's identity key (the room is only for the two of you). */
  oneOnOne?: string;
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
  /** Show incoming files by name and size and wait for Accept (on by default, except for linked devices and "Always accept from"; switch in Settings). Saved on this device only. */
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
  /** Private mode: even trusted contacts never see your internet address. Saved on this device only. */
  privateMode: boolean;
  /** Desktop app: reach Tor only through a bridge that hides it, never plainly. Saved on this device only. */
  hideTorUse: boolean;
  /** Most MiB a second all sending may use; 0 is no limit. Saved on this device only. */
  capMBps: number;
  /** Hold files back while on mobile data or with the browser's data saver on. Saved on this device only. */
  pauseMetered: boolean;
  /** Keep a list of what was sent and received on this device, until cleared. Saved on this device only. */
  keepHistory: boolean;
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
  /** Host: joining by the spoken words is paused until this time (ms since 1970); the room shows a countdown. */
  spokenPausedUntil?: number;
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
  later: [],
  layout: {},
  verified: [],
  verifiedNames: {},
  keyChanged: {},
  decor: DEFAULT_DECOR,
  reduceDecor: false,
  askFirst: true,
  autoAcceptVerified: true,
  userName: '',
  deviceName: '',
  notifyLevel: 'limited',
  discreet: true,
  privateMode: false,
  hideTorUse: false,
  capMBps: 0,
  pauseMetered: true,
  keepHistory: true,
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

