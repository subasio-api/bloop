// Ordered, reliable messages over the iroh relay's datagrams. The relay forwards in order, but drops a
// datagram when the receiver's queue is full or it isn't connected yet, so each packet carries a
// sequence number, the receiver acknowledges what it has (cumulatively), and the sender sends again
// from the first unacknowledged packet when nothing moves for a while (go-back-N). Messages bigger
// than one datagram go in several packets. Pure logic: the caller passes datagrams in and out.
//
// DATA [0][stream u32][seq u32][last u8][bytes]   ACK [1][stream u32][next seq wanted u32]
// A stream id is random per sending side and session, so a restarted sender is told apart from a
// stale one; a receiver starts a new stream only at sequence 0. The relay sees these numbers and
// packet sizes, never what is inside (relay frames are sealed before they get here).
import { MAX_DATAGRAM } from './relayProto.ts';

export const DATA = 0;
export const ACK = 1;
const DATA_HEAD = 10;
const ACK_LEN = 9;

export interface StreamOptions {
  /** Largest datagram (the relay's `MAX_DATAGRAM`). */
  maxDatagram: number;
  /** Packets in flight before waiting for acknowledgements. */
  window: number;
  /** Time without progress before sending again; doubles while nothing moves. */
  rtoMs: number;
  maxRtoMs: number;
  /**
   * The first wait, until anything is acknowledged (doubling too). A stream's first message is often
   * sent before the other device is on the relay, which drops it: a joiner's hello must not wait a
   * whole `rtoMs` for that. Once acknowledgements come, `rtoMs` holds.
   */
  startRtoMs: number;
}

export const DEFAULTS: StreamOptions = {
  maxDatagram: MAX_DATAGRAM,
  window: 64,
  rtoMs: 1500,
  maxRtoMs: 10_000,
  startRtoMs: 250,
};

const u32 = (b: Uint8Array, at: number) => new DataView(b.buffer, b.byteOffset + at, 4).getUint32(0);

export class ReliableStream {
  readonly id = crypto.getRandomValues(new Uint32Array(1))[0];
  private readonly o: StreamOptions;
  /** Packets not yet acknowledged, from sequence `base`; `next` is the first not yet sent. */
  private packets: Uint8Array[] = [];
  private base = 0;
  private next = 0;
  private queued = 0;
  private rto: number;
  private timer?: ReturnType<typeof setTimeout>;
  private rxStream?: number;
  private expected = 0;
  private parts: Uint8Array[] = [];
  private closed = false;

  constructor(
    /** Puts one datagram on the relay (dropped there if the socket is down: the timer sends it again). */
    private readonly out: (datagram: Uint8Array) => void,
    private readonly onMessage: (message: Uint8Array) => void,
    options: Partial<StreamOptions> = {},
  ) {
    this.o = { ...DEFAULTS, ...options };
    this.rto = Math.min(this.o.startRtoMs, this.o.rtoMs);
  }

  /** Bytes given to `send` and not yet acknowledged. */
  get backlog() {
    return this.queued;
  }

  send(message: Uint8Array) {
    if (this.closed) return;
    const room = this.o.maxDatagram - DATA_HEAD;
    const count = Math.max(1, Math.ceil(message.length / room));
    for (let i = 0; i < count; i++) {
      const body = message.subarray(i * room, (i + 1) * room);
      const p = new Uint8Array(DATA_HEAD + body.length);
      const v = new DataView(p.buffer);
      p[0] = DATA;
      v.setUint32(1, this.id);
      v.setUint32(5, this.base + this.packets.length);
      p[9] = i === count - 1 ? 1 : 0;
      p.set(body, DATA_HEAD);
      this.packets.push(p);
      this.queued += body.length;
    }
    this.pump();
  }

  /** One datagram from the other side's stream. */
  receive(d: Uint8Array) {
    if (this.closed) return;
    if (d[0] === ACK && d.length >= ACK_LEN) return this.onAck(u32(d, 1), u32(d, 5));
    if (d[0] !== DATA || d.length < DATA_HEAD) return;
    const stream = u32(d, 1);
    const seq = u32(d, 5);
    if (stream !== this.rxStream) {
      if (seq !== 0) return; // the rest of a stream we never saw start
      this.rxStream = stream;
      this.expected = 0;
      this.parts = [];
    }
    if (seq === this.expected) {
      this.expected++;
      this.parts.push(d.subarray(DATA_HEAD));
      if (d[9] === 1) this.onMessage(join(this.parts.splice(0)));
    }
    // Every packet is answered, a repeat too, so the sender learns where we are.
    const ack = new Uint8Array(ACK_LEN);
    const v = new DataView(ack.buffer);
    ack[0] = ACK;
    v.setUint32(1, stream);
    v.setUint32(5, this.expected);
    this.out(ack);
  }

  /** The way to the relay is back: send what is unacknowledged now rather than at the next timeout. */
  resend() {
    if (this.closed || this.next === this.base) return;
    this.next = this.base;
    this.pump();
  }

  close() {
    this.closed = true;
    clearTimeout(this.timer);
    this.packets = [];
    this.queued = 0;
  }

  private onAck(stream: number, wanted: number) {
    if (stream !== this.id || wanted <= this.base || wanted > this.base + this.packets.length) return;
    for (const p of this.packets.splice(0, wanted - this.base)) this.queued -= p.length - DATA_HEAD;
    this.base = wanted;
    if (this.next < this.base) this.next = this.base;
    this.rto = this.o.rtoMs;
    clearTimeout(this.timer);
    this.timer = undefined;
    this.pump();
  }

  private pump() {
    const end = this.base + Math.min(this.packets.length, this.o.window);
    while (this.next < end) this.out(this.packets[this.next++ - this.base]);
    if (this.packets.length && !this.timer) this.arm();
  }

  private arm() {
    this.timer = setTimeout(() => {
      this.timer = undefined;
      if (this.closed || !this.packets.length) return;
      this.rto = Math.min(this.rto * 2, this.o.maxRtoMs);
      this.next = this.base;
      this.pump();
    }, this.rto);
  }
}

function join(parts: Uint8Array[]): Uint8Array {
  if (parts.length === 1) return parts[0].slice();
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}
