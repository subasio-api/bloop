/** Messages between a device and the signaling server. The server relays `data` without reading it. */
export type ClientMsg =
  | { t: 'relay'; to: string; data: unknown }
  /** Report that a peer failed the PAKE check: it is kicked, and the host counts it (three change the spoken words). */
  | { t: 'bad'; id: string }
  /** Lock or unlock the room. Only the holder of the creator token may. */
  | { t: 'lock'; token: string; on: boolean }
  /** Host only: let a waiting device into the room. */
  | { t: 'approve'; token: string; id: string }
  /** Host only: turn a waiting device away. */
  | { t: 'deny'; token: string; id: string };

export type ServerMsg =
  /** Proves membership of a live room; sent as `Authorization: Bearer` to GET /ice. */
  | { t: 'ice-token'; token: string; exp: number }
  /** Devices you may connect to now. `pending` lists those still waiting for you (the host) to let them in. */
  | { t: 'peers'; ids: string[]; pending?: string[] }
  | { t: 'join'; id: string; pending?: boolean }
  /** You are not in yet: only the host can see you until they allow you. */
  | { t: 'pending' }
  /** The host let you in: connect to these devices. */
  | { t: 'approved'; ids: string[] }
  | { t: 'leave'; id: string }
  | { t: 'relay'; from: string; data: unknown }
  /** Sent to the room's creator only: the token that proves they may lock the room. */
  | { t: 'host'; token: string }
  /** Whether the room currently refuses new devices. Sent to everyone on join and on change. */
  | { t: 'lock'; on: boolean }
  /**
   * Host only, where the devices keep the room (Nostr): three wrong codes changed the room's spoken words
   * to `password`. Links keep working (they carry the room's secret). Three changes within ten minutes
   * pause joining by the spoken code until `pausedUntil` (ms).
   */
  | { t: 'code'; password: string; pausedUntil?: number }
  | {
      t: 'error';
      code:
        | 'no-room'
        | 'taken'
        | 'room-locked'
        | 'full'
        | 'kicked'
        | 'idle'
        | 'denied'
        | 'rate-limited';
    };

export const MAX_PEERS = 10;
/** Wrong codes that change a room's spoken words (never a lock). */
export const MAX_FAILS = 3;
export const IDLE_MS = 30 * 60 * 1000;
/** A room with nobody in it is forgotten after this long (its host can come back until then). */
export const EMPTY_MS = 10 * 60 * 1000;
