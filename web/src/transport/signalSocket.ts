import type { RoomCode } from '@bloop/shared';
import type { HostMemory } from './nostr/keeper.ts';

/** What signaling gives the room: JSON messages both ways, and its state. */
export interface SignalSocket {
  /** A JSON message, as text. */
  onMessage: (data: string) => void;
  onOpen: () => void;
  onError: () => void;
  onClose: (code: number) => void;
  send(data: string): void;
  /** Bytes still waiting to leave. */
  readonly backlog: number;
  readonly state: 'connecting' | 'open' | 'closing' | 'closed';
  /** Try again now instead of waiting for the next automatic attempt. */
  reconnect(): void;
  close(): void;
}

/** Public Nostr relays (`nostr/socket.ts`), loaded only when used: its signing code stays out of the room chunk. */
export const nostrSocket = (
  code: RoomCode,
  id: string,
  query: () => Record<string, string>,
  relays: string[],
  memory?: () => HostMemory,
) =>
  lazySocket(() =>
    import('./nostr/socket.ts').then((m) => m.openNostrSocket(code, id, query, relays, memory)),
  );

/** A socket whose module loads on first use. */
function lazySocket(load: () => Promise<SignalSocket>): SignalSocket {
  let inner: SignalSocket | undefined;
  let closed = false;
  const s: SignalSocket = {
    onMessage: () => {},
    onOpen: () => {},
    onError: () => {},
    onClose: () => {},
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
