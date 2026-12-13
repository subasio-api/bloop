import {
  PROTOCOLS,
  canonicalUrl,
  clientAuth,
  datagramTo,
  pong,
  readFrame,
  relaySocketUrl,
} from './relayProto.ts';

export interface RelayClientHooks {
  /** The relay let us in (also after each reconnect). */
  onUp(): void;
  onDown(): void;
  onDatagram(from: Uint8Array, datagram: Uint8Array): void;
  /** An endpoint that sent to us has left the relay. */
  onGone(id: Uint8Array): void;
  note(line: string): void;
}

const MAX_BACKOFF_MS = 30_000;

/**
 * One WebSocket to one iroh relay, as this session's endpoint (`secret`): the handshake, the relay's
 * pings, and datagrams both ways. It reconnects by itself until closed.
 */
export class RelayClient {
  private ws?: WebSocket;
  private ready = false;
  private closed = false;
  private backoff = 500;
  private timer?: ReturnType<typeof setTimeout>;

  constructor(
    readonly url: string,
    private readonly secret: Uint8Array,
    private readonly hooks: RelayClientHooks,
  ) {
    this.open();
  }

  /** Let in by the relay, so datagrams can go both ways. */
  get up() {
    return this.ready;
  }

  /** Bytes the browser hasn't sent yet (none while down: those are dropped, not waiting). */
  get backlog() {
    return this.ready ? (this.ws?.bufferedAmount ?? 0) : 0;
  }

  /** A datagram for endpoint `to`; dropped while not up (the stream above sends it again). */
  send(to: Uint8Array, datagram: Uint8Array) {
    if (this.ready) this.ws!.send(datagramTo(to, datagram) as Uint8Array<ArrayBuffer>);
  }

  close() {
    this.closed = true;
    clearTimeout(this.timer);
    this.ws?.close();
  }

  private open() {
    if (this.closed) return;
    let ws: WebSocket;
    try {
      ws = new WebSocket(relaySocketUrl(this.url), PROTOCOLS);
    } catch (e) {
      this.hooks.note(`iroh relay ${this.url}: ${String(e)}`);
      return this.later();
    }
    ws.binaryType = 'arraybuffer';
    this.ws = ws;
    // v3 signs the challenge together with the relay's URL; v2 (older relays) without.
    let bound: string | undefined;
    ws.onopen = () => {
      if (!PROTOCOLS.includes(ws.protocol)) {
        this.hooks.note(`iroh relay ${this.url}: no common protocol ("${ws.protocol}")`);
        return ws.close();
      }
      bound = ws.protocol === PROTOCOLS[0] ? canonicalUrl(this.url) : undefined;
    };
    ws.onmessage = (m) => {
      if (this.ws !== ws || !(m.data instanceof ArrayBuffer)) return;
      try {
        this.onFrame(ws, new Uint8Array(m.data), bound);
      } catch (e) {
        this.hooks.note(`iroh relay ${this.url}: ${String(e)}`);
        ws.close();
      }
    };
    ws.onclose = () => {
      if (this.ws !== ws) return;
      const was = this.ready;
      this.ready = false;
      if (was) this.hooks.onDown();
      this.later();
    };
  }

  private onFrame(ws: WebSocket, buf: Uint8Array, bound: string | undefined) {
    const f = readFrame(buf);
    switch (f.t) {
      case 'challenge':
        return ws.send(clientAuth(this.secret, f.challenge, bound) as Uint8Array<ArrayBuffer>);
      case 'confirmed':
        this.ready = true;
        this.backoff = 500;
        this.hooks.note(`iroh relay ${this.url}: up (${ws.protocol})`);
        return this.hooks.onUp();
      case 'denied':
        this.hooks.note(`iroh relay ${this.url}: refused (${f.reason})`);
        return ws.close();
      case 'datagrams':
        if (this.ready) for (const d of f.datagrams) this.hooks.onDatagram(f.from, d);
        return;
      case 'gone':
        return this.hooks.onGone(f.id);
      case 'ping':
        return ws.send(pong(f.payload) as Uint8Array<ArrayBuffer>);
      case 'restarting':
        // The relay is going away for a moment: reconnect (onclose waits its backoff).
        return ws.close();
    }
  }

  private later() {
    if (this.closed) return;
    const wait = this.backoff;
    this.backoff = Math.min(this.backoff * 2, MAX_BACKOFF_MS);
    this.timer = setTimeout(() => this.open(), wait);
  }
}
