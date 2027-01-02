// What the app answers with.
import type { PeopleView } from "./people-view";
import type { Thumb } from "./request-cards";
import type { Reply } from "./history-thread";
import type { UpdateStatus } from "./update-gate";
import type { Overview } from "./message-rules";
import type { Reach } from "./reach-view";
import type { Calls } from "./call-view";
import type { SoundChoice } from "./sound-settings";

export type Peer = { name: string; id: string };
export type Presence = {
  state: "Checking" | "Reachable" | "Unreachable";
  route: string;
  rtt: number;
};
export type Job = {
  id: string;
  file: string;
  peer: string;
  count: number;
  total: number;
  done: number;
  speed: number;
  route: string;
  rtt: number;
  state: string;
  error: string;
  path?: string;
  sending: boolean;
  stalled: boolean;
  failed: number;
  notes: string[];
  retry: boolean;
  programs: number;
  message: string;
  at: number;
  files?: [string, number][];
  /** What was picked to send, as paths on this computer. */
  sources?: string[];
  /** Where each received file was saved, as paths on this computer. */
  received?: string[];
  /** Sender previews by position in `files`. */
  previews?: Record<string, Thumb>;
  /** The files wait in the receiver's holding area. */
  held?: boolean;
  /** The transfer's manifest id, which replies name. */
  transfer?: string;
  /** Replies from both sides, oldest first. */
  replies?: Reply[];
};
/** A transfer kept in the holding area while nobody answered. */
export type Held = {
  id: string;
  peer: string;
  heldAt: number;
  /** The sender's keep-for hint in ms; 0 or missing means none. */
  expiryHint?: number;
  message: string;
  /** The transfer's manifest id. */
  transfer?: string;
  total: number;
  count: number;
  /** `entry` is the file's position in the transfer, which saving takes. */
  files: { entry: number; name: string; size: number; thumb?: Thumb }[];
};
export type Snapshot = {
  /** Orders this answer against pushed job updates (see `live.ts`). */
  seq?: number;
  /** The updater; `required` blocks sending and pairing until installed. */
  update?: UpdateStatus;
  sharing: boolean;
  version: string;
  name: string;
  key: string;
  id: string;
  online: boolean;
  relayStatus: string;
  /** This computer has a key for the fast lane. */
  lane?: boolean;
  /** This build's own relays; empty means the public relay only. */
  relays?: string[];
  /** The relay this computer waits on: "own", "fallback", "public", "none". */
  home?: string;
  discovery: boolean;
  presence: Record<string, Presence>;
  warnings: string[];
  folder: string;
  peers: Peer[];
  args: string[];
  jobs: Job[];
  history: Job[];
  held?: Held[];
  pairing: { code: string; peer: string | null; error: string } | null;
  preparing: { done: number; total: number } | null;
  people?: PeopleView;
  /** Optional parts this version has whole; missing means none. */
  modules?: string[];
  /** Bloop Message, while it is on and works; missing otherwise. */
  messages?: Overview;
  /** Bloop Interact, while it is on; missing otherwise. */
  call?: Calls;
  /** Bloop Reach, while it is on; missing otherwise. */
  reach?: Reach;
  prefs: {
    /** How this person talks, once they chose something. */
    sound?: SoundChoice;
    blocked?: Record<string, string>;
    known_only?: boolean;
    no_history?: boolean;
    no_file_menu?: boolean;
    groups?: Record<string, string[]>;
    alias?: string;
    last?: string;
    beam?: boolean;
    light: boolean;
    system_theme?: boolean;
    offline: boolean;
    trusted: string[];
    login: boolean;
    saved: Record<string, string>;
    labels?: Record<string, string>;
    pinned?: string[];
    colors?: Record<string, string>;
    phones?: string[];
    hold_after_secs?: number;
    /** The personal relay chosen in Settings; empty uses this build's list. */
    relay?: string;
    /** The optional parts turned on; missing means all off. */
    modules?: Partial<Record<string, boolean>>;
  };
};
export type QR = { text: string; svg: string };
