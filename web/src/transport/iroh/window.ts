// How much a ReliableStream may have in flight, and how long it waits before sending again.
// The wait follows RFC 6298 (smoothed round trip and its variation; doubled per timeout). The window
// grows like TCP's: by one packet per packet acknowledged until the first loss (slow start), then by
// about one packet per round trip; a loss cuts it to 70%, once per window, and a timeout drops it to
// the minimum. Pure logic: the stream feeds it samples and events.

export interface WindowOptions {
  /** Packets in flight at the start. */
  initial: number;
  min: number;
  max: number;
  /** The wait before any round trip was measured (the first message often meets an empty relay). */
  startRtoMs: number;
  minRtoMs: number;
  maxRtoMs: number;
}

export const WINDOW_DEFAULTS: WindowOptions = {
  initial: 16,
  min: 2,
  max: 256,
  startRtoMs: 250,
  minRtoMs: 300,
  maxRtoMs: 10_000,
};

export class Window {
  private cwnd: number;
  private ssthresh: number;
  private srtt?: number;
  private rttvar = 0;
  private wait: number;
  /** Losses of packets sent before this send order belong to a cut already made. */
  private recoverFrom = -1;

  constructor(private readonly o: WindowOptions = WINDOW_DEFAULTS) {
    this.cwnd = o.initial;
    this.ssthresh = o.max;
    this.wait = o.startRtoMs;
  }

  /** Packets allowed in flight now. */
  get limit() {
    return Math.max(this.o.min, Math.floor(this.cwnd));
  }

  /** The current retransmission timeout. */
  get rto() {
    return this.wait;
  }

  /** The smoothed round trip, once one was measured. */
  get rtt() {
    return this.srtt;
  }

  /** A round trip measured on a packet sent once (never on a repeat: its answer is ambiguous). */
  sample(ms: number) {
    const r = Math.max(0, ms);
    if (this.srtt === undefined) {
      this.srtt = r;
      this.rttvar = r / 2;
    } else {
      this.rttvar = 0.75 * this.rttvar + 0.25 * Math.abs(this.srtt - r);
      this.srtt = 0.875 * this.srtt + 0.125 * r;
    }
    this.wait = clamp(this.srtt + Math.max(10, 4 * this.rttvar), this.o.minRtoMs, this.o.maxRtoMs);
  }

  /** `n` packets newly acknowledged. */
  acked(n: number) {
    if (n <= 0) return;
    if (this.cwnd < this.ssthresh) this.cwnd += n;
    else this.cwnd += n / this.cwnd;
    this.cwnd = Math.min(this.cwnd, this.o.max);
  }

  /**
   * A packet with send order `order` was lost; `latest` is the newest send order so far. Halves the
   * window once for all the losses of one window.
   */
  lost(order: number, latest: number) {
    if (order < this.recoverFrom) return;
    this.ssthresh = Math.max(this.o.min, this.cwnd * BETA);
    this.cwnd = this.ssthresh;
    this.recoverFrom = latest + 1;
  }

  /** Nothing was acknowledged for a whole timeout. */
  timedOut(latest: number) {
    this.ssthresh = Math.max(this.o.min, this.cwnd / 2);
    this.cwnd = this.o.min;
    this.recoverFrom = latest + 1;
    this.wait = Math.min(this.wait * 2, this.o.maxRtoMs);
  }
}

/**
 * What a loss leaves of the window (CUBIC's 0.7, gentler than Reno's half): the relay also drops for
 * reasons that aren't this stream's fault (another sender filled its queue).
 */
const BETA = 0.7;

const clamp =(x: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, x));
