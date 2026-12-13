// Ordered, reliable messages over the iroh relay's datagrams. The relay forwards in order but drops a
// datagram when the receiver's queue is full or it isn't connected yet, so each packet carries a
// sequence number. The receiver keeps what arrives after a gap and acknowledges selectively
// (`sack.ts`); the sender sends again only the holes, paces itself on the socket, and sizes what it
// has in flight from the round trip and the losses it sees (`window.ts`). Messages bigger than one
// datagram go in several packets. Pure logic: the caller passes datagrams in and out.
//
// DATA [0][stream u32][seq u32][last u8][bytes]   ACK: see `sack.ts`
// A stream id is random per sending side and session, so a restarted sender is told apart from a
// stale one; a receiver starts a new stream only at sequence 0 and never goes back to one it left.
// The relay sees these numbers and packet sizes, never what is inside (frames are sealed before).
import { MAX_DATAGRAM } from './relayProto.ts';
import { ACK, Reorder, decodeAck, type Ack } from './sack.ts';
import { WINDOW_DEFAULTS, Window, type WindowOptions } from './window.ts';

export { ACK };
export const DATA = 0;
const DATA_HEAD = 10;
/** Packets the receiver keeps past a gap; the sender never runs further ahead of its oldest. */
export const RX_LIMIT = 512;
/** A packet is taken as lost once this many sent after it have arrived. */
const REORDER = 3;
/** The socket is full: look again this soon. */
const PACE_MS = 5;
/** Replaced streams remembered, so a late packet of one never takes over again. */
const RETIRED = 8;

export interface StreamOptions extends WindowOptions {
  /** Largest datagram (the relay's `MAX_DATAGRAM`). */
  maxDatagram: number;
  /** May another datagram go to the socket now? Paces on the WebSocket's `bufferedAmount`. */
  canSend: () => boolean;
  now: () => number;
}

export const DEFAULTS: StreamOptions = {
  ...WINDOW_DEFAULTS,
  maxDatagram: MAX_DATAGRAM,
  canSend: () => true,
  now: () => performance.now(),
};

interface Packet {
  bytes: Uint8Array;
  body: number;
  /** Send order of its latest sending; -1 until sent. */
  order: number;
  sentAt: number;
  resent: boolean;
  sacked: boolean;
  lost: boolean;
}

const u32 = (b: Uint8Array, at: number) => new DataView(b.buffer, b.byteOffset + at, 4).getUint32(0);

export class ReliableStream {
  readonly id = crypto.getRandomValues(new Uint32Array(1))[0];
  private readonly o: StreamOptions;
  private readonly win: Window;
  /** Packets not yet acknowledged, from sequence `base`; `next` is the first never sent. */
  private packets: Packet[] = [];
  private base = 0;
  private next = 0;
  private order = 0;
  private queued = 0;
  /** Each message not yet wholly acknowledged, by the sequence of its last packet. */
  private messages: { last: number; message: Uint8Array }[] = [];
  private timer?: ReturnType<typeof setTimeout>;
  private kick?: ReturnType<typeof setTimeout>;
  private acks = 0;
  private progressAt = 0;
  private rx?: number;
  private retired: number[] = [];
  private reorder = new Reorder(RX_LIMIT);
  private parts: Uint8Array[] = [];
  private closed = false;

  constructor(
    /** Puts one datagram on the relay (dropped there if the socket is down: the timer sends it again). */
    private readonly out: (datagram: Uint8Array) => void,
    private readonly onMessage: (message: Uint8Array) => void,
    options: Partial<StreamOptions> = {},
  ) {
    this.o = { ...DEFAULTS, ...options };
    this.win = new Window(this.o);
  }

  /** Bytes given to `send` and not yet acknowledged. */
  get backlog() {
    return this.queued;
  }

  /** The other side has answered at least once: this way works. */
  get proven() {
    return this.acks > 0;
  }

  /** How long packets have been in flight with no acknowledgement (0 when nothing is in flight). */
  stalledFor(): number {
    return this.inFlight() ? this.o.now() - this.progressAt : 0;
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
      this.packets.push({ bytes: p, body: body.length, order: -1, sentAt: 0, resent: false, sacked: false, lost: false });
      this.queued += body.length;
    }
    this.messages.push({ last: this.base + this.packets.length - 1, message });
    if (!this.inFlight()) this.progressAt = this.o.now();
    this.pump();
  }

  /** One datagram from the other side's stream. */
  receive(d: Uint8Array) {
    if (this.closed) return;
    if (d[0] === ACK) {
      const a = decodeAck(d);
      if (a) this.onAck(a);
      return;
    }
    if (d[0] !== DATA || d.length < DATA_HEAD) return;
    const stream = u32(d, 1);
    const seq = u32(d, 5);
    if (stream !== this.rx) {
      // A stream that was replaced, or the rest of one we never saw start while another runs: no
      // answer. The first stream may start past a lost packet 0: what comes after it is kept.
      if (this.retired.includes(stream) || (seq !== 0 && (this.rx !== undefined || seq >= RX_LIMIT))) return;
      if (this.rx !== undefined) this.retired = [...this.retired, this.rx].slice(-RETIRED);
      this.rx = stream;
      this.reorder = new Reorder(RX_LIMIT);
      this.parts = [];
    }
    for (const p of this.reorder.take(seq, d)) {
      this.parts.push(p.subarray(DATA_HEAD));
      if (p[9] === 1) this.onMessage(join(this.parts.splice(0)));
      if (this.closed) return;
    }
    // Every packet is answered, a repeat too, so the sender learns where we are.
    this.out(this.reorder.ack(stream));
  }

  /** The way to the relay is back: send what is unacknowledged now rather than at the next timeout. */
  resend() {
    if (this.closed) return;
    for (const p of this.packets) if (p.order >= 0 && !p.sacked) p.lost = true;
    this.pump();
  }

  /** Closes the stream and gives back every message the other side hasn't wholly acknowledged. */
  takeUnacked(): Uint8Array[] {
    const left = this.messages.map((m) => m.message);
    this.close();
    return left;
  }

  close() {
    this.closed = true;
    clearTimeout(this.timer);
    clearTimeout(this.kick);
    this.timer = this.kick = undefined;
    this.packets = [];
    this.messages = [];
    this.queued = 0;
  }

  private onAck(a: Ack) {
    if (a.stream !== this.id || a.next < this.base || a.next > this.next) return;
    this.acks++;
    let newly = 0;
    let timed: Packet | undefined;
    const counts = (p: Packet) => {
      newly++;
      if (!p.resent && (!timed || p.order > timed.order)) timed = p;
    };
    for (; this.base < a.next; this.base++) {
      const p = this.packets.shift()!;
      if (!p.sacked) counts(p);
      this.queued -= p.body;
    }
    while (this.messages.length && this.messages[0].last < this.base) this.messages.shift();
    for (const s of a.sacked) {
      const p = this.packets[s - this.base];
      if (!p || p.sacked || p.order < 0) continue;
      p.sacked = true;
      p.lost = false;
      counts(p);
    }
    if (timed) this.win.sample(this.o.now() - timed.sentAt);
    if (newly) {
      this.progressAt = this.o.now();
      this.win.acked(newly);
      if (a.sacked.length) this.findLost();
      clearTimeout(this.timer);
      this.timer = undefined;
    }
    this.pump();
  }

  /** Marks as lost each packet that several packets sent after it overtook. */
  private findLost() {
    const later: number[] = [];
    for (const p of this.packets) if (p.sacked) later.push(p.order);
    if (later.length < REORDER) return;
    later.sort((x, y) => y - x);
    const overtaken = later[REORDER - 1];
    for (const p of this.packets) {
      if (p.sacked || p.lost || p.order < 0 || p.order >= overtaken) continue;
      p.lost = true;
      this.win.lost(p.order, this.order - 1);
    }
  }

  private inFlight() {
    let n = 0;
    for (const p of this.packets) if (p.order >= 0 && !p.sacked && !p.lost) n++;
    return n;
  }

  private pump() {
    if (this.closed) return;
    let flight = this.inFlight();
    let lostAt = 0;
    while (flight < this.win.limit) {
      while (lostAt < this.packets.length && !this.packets[lostAt].lost) lostAt++;
      let p: Packet | undefined = this.packets[lostAt];
      if (!p) {
        const ahead = this.next - this.base;
        if (ahead >= this.packets.length || ahead >= RX_LIMIT) break;
        p = this.packets[ahead];
      }
      if (!this.o.canSend()) {
        this.kick ??= setTimeout(() => ((this.kick = undefined), this.pump()), PACE_MS);
        break;
      }
      if (p.order >= 0) p.resent = true;
      else this.next++;
      p.lost = false;
      p.order = this.order++;
      p.sentAt = this.o.now();
      this.out(p.bytes);
      flight++;
    }
    if (flight && !this.timer) this.arm();
  }

  private arm() {
    this.timer = setTimeout(() => {
      this.timer = undefined;
      if (this.closed || !this.inFlight()) return;
      // Nothing came back for a whole timeout: everything in flight is sent again, more slowly.
      this.win.timedOut(this.order - 1);
      for (const p of this.packets) if (p.order >= 0 && !p.sacked) p.lost = true;
      this.pump();
    }, this.win.rto);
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
