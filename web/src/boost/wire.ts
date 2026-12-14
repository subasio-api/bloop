/**
 * How sealed frames travel in one HTTP body (`native/boost/outbound.rs`): each after its length,
 * 4 bytes big-endian.
 */

export const PREFIX = 4;

/** Frames, each after its length. */
export function prefixed(frames: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(frames.reduce((n, f) => n + PREFIX + f.length, 0));
  let at = 0;
  for (const f of frames) {
    new DataView(out.buffer).setUint32(at, f.length);
    out.set(f, at + PREFIX);
    at += PREFIX + f.length;
  }
  return out;
}

/** Splits a streamed body into frames as its pieces arrive, without copying the whole body. */
export class FrameReader {
  private pieces: Uint8Array[] = [];
  private held = 0;
  private readonly max: number;

  constructor(max: number) {
    this.max = max;
  }

  /** Takes the next piece of the body; returns the frames now complete. */
  push(piece: Uint8Array): Uint8Array[] {
    this.pieces.push(piece);
    this.held += piece.length;
    const frames: Uint8Array[] = [];
    for (;;) {
      if (this.held < PREFIX) break;
      const len = new DataView(this.peek(PREFIX).buffer).getUint32(0);
      if (len > this.max) throw new Error('A frame was too long: the response is damaged.');
      if (this.held < PREFIX + len) break;
      this.take(PREFIX);
      frames.push(this.take(len));
    }
    return frames;
  }

  /** True if nothing is left over (the body ended between frames). */
  get empty(): boolean {
    return this.held === 0;
  }

  private peek(n: number): Uint8Array {
    const out = new Uint8Array(n);
    let at = 0;
    for (const p of this.pieces) {
      const part = p.subarray(0, n - at);
      out.set(part, at);
      at += part.length;
      if (at === n) break;
    }
    return out;
  }

  private take(n: number): Uint8Array {
    const first = this.pieces[0];
    if (first && first.length >= n) {
      const out = first.subarray(0, n);
      if (first.length === n) this.pieces.shift();
      else this.pieces[0] = first.subarray(n);
      this.held -= n;
      return out;
    }
    const out = this.peek(n);
    let left = n;
    while (left > 0) {
      const p = this.pieces[0]!;
      if (p.length <= left) {
        left -= p.length;
        this.pieces.shift();
      } else {
        this.pieces[0] = p.subarray(left);
        left = 0;
      }
    }
    this.held -= n;
    return out;
  }
}
