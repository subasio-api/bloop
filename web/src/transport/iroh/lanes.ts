// Relay frames to one device over several lanes: each lane is its own endpoint on the relay, so its
// own WebSocket and its own ReliableStream, and a big transfer is not held to one TCP connection's
// pace. Lane 0 alone carries everything until more than `STRIPE_AT` waits on it; then frames go to
// whichever proven lane has the least waiting. Each frame carries a message index, so the receiver
// puts them back in order and drops a repeat; a lane that stops answering gives its frames to lane 0.
//
// With a device that has no lanes (an older version) there is one lane and no index: as before.
// LANE MESSAGE [kind u8: 0 frame, 1 probe][index u32][frame]
import { ReliableStream, type StreamOptions } from './reliable.ts';

/** Lanes per device pair, the first included. */
export const LANES = 3;
/** Frames go on more lanes once this much waits on the first. */
export const STRIPE_AT = 1024 * 1024;
/** A lane with packets unanswered this long hands its frames to the first. */
export const STALL_MS = 3000;
const FRAME = 0;
const PROBE = 1;
const HEAD = 5;

/** How a lane's datagrams leave. */
export interface LaneWire {
  out(datagram: Uint8Array): void;
  canSend(): boolean;
}

export class Lanes {
  private streams: ReliableStream[];
  private index = 0;
  private expected = 0;
  private held = new Map<number, Uint8Array>();
  private watch?: ReturnType<typeof setInterval>;

  constructor(
    private readonly wires: LaneWire[],
    private readonly deliver: (frame: Uint8Array) => void,
    private readonly options: Partial<StreamOptions> = {},
  ) {
    this.streams = wires.map((_, i) => this.stream(i));
  }

  /** Lanes in use (1 with an older device). */
  get count() {
    return this.wires.length;
  }

  /** Bytes given and not yet acknowledged, on every lane (a lane not yet proven holds only its probe). */
  get backlog() {
    return this.streams.reduce((n, s, i) => n + (i === 0 || s.proven ? s.backlog : 0), 0);
  }

  send(frame: Uint8Array) {
    if (this.count === 1) return this.streams[0].send(frame);
    this.pick().send(withHead(FRAME, this.index++, frame));
    this.watch ??= setInterval(() => this.check(), 1000);
  }

  /** A datagram that came on lane `lane`. */
  receive(lane: number, d: Uint8Array) {
    this.streams[lane]?.receive(d);
  }

  /** Each extra lane says hello, so it is known to work before frames go on it. */
  probe() {
    for (let i = 1; i < this.count; i++) this.streams[i].send(withHead(PROBE, 0, new Uint8Array(0)));
  }

  /** Lane `lane`'s socket is back. */
  resend(lane: number) {
    this.streams[lane]?.resend();
  }

  /** Closes every lane and gives back the frames not yet acknowledged, in the order they were sent. */
  takeUnacked(): Uint8Array[] {
    this.stop();
    const all = this.streams.flatMap((s) => s.takeUnacked());
    if (this.count === 1) return all;
    return all
      .filter((m) => m[0] === FRAME)
      .sort((x, y) => indexOf(x) - indexOf(y))
      .map((m) => m.subarray(HEAD));
  }

  close() {
    this.stop();
    for (const s of this.streams) s.close();
  }

  private stream(lane: number) {
    const w = this.wires[lane];
    return new ReliableStream(w.out, (m) => this.onMessage(m), { ...this.options, canSend: w.canSend });
  }

  private onMessage(m: Uint8Array) {
    if (this.count === 1) return this.deliver(m);
    if (m.length < HEAD || m[0] !== FRAME) return; // a probe: it only had to arrive
    const i = indexOf(m);
    if (i < this.expected || this.held.has(i)) return; // a repeat (sent again after a lane stalled)
    this.held.set(i, m.subarray(HEAD));
    for (let f; (f = this.held.get(this.expected)); this.expected++) {
      this.held.delete(this.expected);
      this.deliver(f);
    }
  }

  /** The first lane, or once it is busy, the proven lane with the least waiting. */
  private pick(): ReliableStream {
    let best = this.streams[0];
    if (best.backlog < STRIPE_AT) return best;
    for (const s of this.streams.slice(1))
      if (s.proven && s.stalledFor() < STALL_MS / 2 && s.backlog < best.backlog) best = s;
    return best;
  }

  /** A lane that stopped answering starts over, and its frames go on the first lane. */
  private check() {
    for (let i = 1; i < this.count; i++) {
      if (!this.streams[i].proven || this.streams[i].stalledFor() < STALL_MS) continue;
      const left = this.streams[i].takeUnacked();
      this.streams[i] = this.stream(i);
      this.streams[i].send(withHead(PROBE, 0, new Uint8Array(0)));
      for (const m of left) if (m[0] === FRAME) this.streams[0].send(m);
    }
    if (!this.backlog) this.stop();
  }

  private stop() {
    clearInterval(this.watch);
    this.watch = undefined;
  }
}

function withHead(kind: number, index: number, frame: Uint8Array) {
  const out = new Uint8Array(HEAD + frame.length);
  out[0] = kind;
  new DataView(out.buffer).setUint32(1, index);
  out.set(frame, HEAD);
  return out;
}

const indexOf = (m: Uint8Array) => new DataView(m.buffer, m.byteOffset, HEAD).getUint32(1);
