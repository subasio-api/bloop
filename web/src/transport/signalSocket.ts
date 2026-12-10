import PartySocket from 'partysocket';
import type { RoomCode } from '@bloop/shared';
import { SIGNAL_HOST, SIGNAL_WS_PROTOCOL } from '../lib/env.ts';

/** What a signaling backend must give the room: text and binary messages both ways, and its state. */
export interface SignalSocket {
  /** Text (JSON) and binary (relay frame) messages from the server. */
  onMessage: (data: string | ArrayBuffer) => void;
  onOpen: () => void;
  onError: () => void;
  onClose: (code: number) => void;
  /** Does it carry relay frames (the encrypted relay route)? Without, only a direct link carries the session. */
  readonly frames: boolean;
  /** Can a relay frame reach this device now? (Only the mix knows per device; else `frames`.) */
  framesTo?(id: string): boolean;
  /** Relay frames can reach device `id` now, where they couldn't (only the mix calls it). */
  onFramesTo?: (id: string) => void;
  /** Is a backend with relay frames (the Worker) connected now? Only the mix says. */
  readonly framesOpen?: boolean;
  send(data: string | Uint8Array): void;
  /** Bytes still waiting to leave. */
  readonly backlog: number;
  readonly state: 'connecting' | 'open' | 'closing' | 'closed';
  /** Try again now instead of waiting for the next automatic attempt. */
  reconnect(): void;
  close(): void;
}

const STATES = ['connecting', 'open', 'closing', 'closed'] as const;

/** The Cloudflare Worker, the first backend. The only module that imports `partysocket`. */
export function workerSocket(
  room: string,
  id: string,
  query: Record<string, string> | (() => Record<string, string>),
): SignalSocket {
  const ws = new PartySocket({
    host: SIGNAL_HOST,
    protocol: SIGNAL_WS_PROTOCOL,
    party: 'room',
    room,
    id,
    query,
  });
  ws.binaryType = 'arraybuffer';
  const s: SignalSocket = {
    onMessage: () => {},
    onOpen: () => {},
    onError: () => {},
    onClose: () => {},
    frames: true,
    send: (data) => ws.send(data as string | ArrayBufferView<ArrayBuffer>),
    get backlog() {
      return ws.bufferedAmount;
    },
    get state() {
      return STATES[ws.readyState] ?? 'closed';
    },
    reconnect: () => ws.reconnect(),
    close: () => ws.close(),
  };
  ws.addEventListener('open', () => s.onOpen());
  ws.addEventListener('error', () => s.onError());
  ws.addEventListener('message', (e) => s.onMessage(e.data as string | ArrayBuffer));
  ws.addEventListener('close', (e) => s.onClose(e.code));
  return s;
}

/** Public Nostr relays (`nostr/socket.ts`), loaded only when used: its signing code stays out of the room chunk. */
export const nostrSocket = (
  code: RoomCode,
  id: string,
  query: () => Record<string, string>,
  relays: string[],
) =>
  lazySocket(() =>
    import('./nostr/socket.ts').then((m) => m.openNostrSocket(code, id, query, relays)),
  );

/** Public WebSocket trackers (`tracker/socket.ts`), loaded only when used. */
export const trackerSocket = (
  code: RoomCode,
  id: string,
  query: () => Record<string, string>,
  trackers: string[],
) =>
  lazySocket(() =>
    import('./tracker/socket.ts').then((m) => m.openTrackerSocket(code, id, query, trackers)),
  );

/** A backend without relay frames whose module loads on first use. */
function lazySocket(load: () => Promise<SignalSocket>): SignalSocket {
  let inner: SignalSocket | undefined;
  let closed = false;
  const s: SignalSocket = {
    onMessage: () => {},
    onOpen: () => {},
    onError: () => {},
    onClose: () => {},
    frames: false,
    // Nothing is sent before the room opens, and it opens only once the module is here.
    send: (data) => inner?.send(data),
    get backlog() {
      return inner?.backlog ?? 0;
    },
    get state() {
      return closed ? 'closed' : (inner?.state ?? 'connecting');
    },
    reconnect: () => inner?.reconnect(),
    close() {
      closed = true;
      inner?.close();
    },
  };
  load().then(
    (opened) => {
      if (closed) return opened.close();
      inner = opened;
      inner.onMessage = (d) => s.onMessage(d);
      inner.onOpen = () => s.onOpen();
      inner.onError = () => s.onError();
      inner.onClose = (c) => s.onClose(c);
    },
    () => s.onError(),
  );
  return s;
}
