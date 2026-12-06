/** Messages between a device and the signaling server. The server relays `data` without reading it. */
export type ClientMsg =
  | { t: 'relay'; to: string; data: unknown }
  /** Report that a peer failed the PAKE check: the server kicks it and counts toward the lock. */
  | { t: 'bad'; id: string }
  /** Lock or unlock the room. Only the holder of the creator token may. */
  | { t: 'lock'; token: string; on: boolean };

export type ServerMsg =
  /** Proves membership of a live room; sent as `Authorization: Bearer` to GET /ice. */
  | { t: 'ice-token'; token: string; exp: number }
  | { t: 'peers'; ids: string[] }
  | { t: 'join'; id: string }
  | { t: 'leave'; id: string }
  | { t: 'relay'; from: string; data: unknown }
  /** Sent to the room's creator only: the token that proves they may lock the room. */
  | { t: 'host'; token: string }
  /** Whether the room currently refuses new devices. Sent to everyone on join and on change. */
  | { t: 'lock'; on: boolean }
  | {
      t: 'error';
      code: 'no-room' | 'taken' | 'locked' | 'room-locked' | 'full' | 'kicked' | 'idle';
    };

export const MAX_PEERS = 10;
export const MAX_FAILS = 3;
export const IDLE_MS = 30 * 60 * 1000;
