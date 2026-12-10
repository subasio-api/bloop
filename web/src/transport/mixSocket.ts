import type { ServerMsg } from '@bloop/shared';
import type { SignalSocket } from './signalSocket.ts';
import { SignalMix, type MixBackend } from './signalMix.ts';

/** A backend in the mix and how to open it with the query it should send. */
export interface MixPart {
  backend: MixBackend;
  open(query: () => Record<string, string>): SignalSocket;
}

/** A backend that never opens (its servers are blocked) stops counting as one that may answer. */
const GIVE_UP_MS = 15_000;

/** The recipient of an outgoing relay frame: [idLen][peer id utf8][frame]. */
const frameRecipient = (buf: Uint8Array) => new TextDecoder().decode(buf.subarray(1, 1 + buf[0]));

/** Every signaling backend at once, as one socket: see `SignalMix` for how they are merged. */
export function mixSocket(parts: MixPart[], query: () => Record<string, string>): SignalSocket {
  const sockets: SignalSocket[] = [];
  const mix = new SignalMix(
    parts.map((p) => p.backend),
    {
      toApp: (m: ServerMsg) => s.onMessage(JSON.stringify(m)),
      toBackend: (i, m) => sockets[i]?.send(JSON.stringify(m)),
      closeBackend: (i) => sockets[i]?.close(),
      framesReach: (id) => s.onFramesTo?.(id),
    },
  );
  let closed = false;
  const s: SignalSocket = {
    onMessage: () => {},
    onOpen: () => {},
    onError: () => {},
    onClose: () => {},
    frames: parts.some((p) => p.backend.frames),
    framesTo: (id) => mix.framesTo(id) >= 0,
    get framesOpen() {
      return sockets.some((x, i) => parts[i].backend.frames && x.state === 'open');
    },
    send(data) {
      if (typeof data === 'string') return mix.fromApp(JSON.parse(data));
      const i = mix.framesTo(frameRecipient(data));
      if (i >= 0) sockets[i].send(data);
    },
    get backlog() {
      return sockets.reduce((n, x) => n + x.backlog, 0);
    },
    get state() {
      if (closed) return 'closed';
      const states = sockets.map((x) => x.state);
      return states.includes('open') ? 'open' : 'connecting';
    },
    reconnect: () => sockets.forEach((x) => x.reconnect()),
    close() {
      closed = true;
      sockets.forEach((x) => x.close());
    },
  };
  parts.forEach((p, i) => {
    const x = p.open(() => mix.query(i, query()));
    sockets[i] = x;
    let everOpen = false;
    const giveUp = setTimeout(() => !everOpen && mix.closed(i), GIVE_UP_MS);
    x.onOpen = () => {
      everOpen = true;
      clearTimeout(giveUp);
      mix.opened(i);
      s.onOpen();
    };
    x.onError = () => s.onError();
    x.onClose = (code) => {
      if (mix.closed(i) && !closed) s.onClose(code);
    };
    x.onMessage = (d) => {
      if (typeof d !== 'string') return s.onMessage(d);
      mix.fromBackend(i, JSON.parse(d) as ServerMsg);
    };
  });
  return s;
}
