import PartySocket from 'partysocket';
import { SIGNAL_HOST, SIGNAL_WS_PROTOCOL } from '../lib/env.ts';

/** What a signaling backend must give the room: text and binary messages both ways, and its state. */
export interface SignalSocket {
  /** Text (JSON) and binary (relay frame) messages from the server. */
  onMessage: (data: string | ArrayBuffer) => void;
  onOpen: () => void;
  onError: () => void;
  onClose: (code: number) => void;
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
  const ws = new PartySocket({ host: SIGNAL_HOST, protocol: SIGNAL_WS_PROTOCOL, party: 'room', room, id, query });
  ws.binaryType = 'arraybuffer';
  const s: SignalSocket = {
    onMessage: () => {},
    onOpen: () => {},
    onError: () => {},
    onClose: () => {},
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
