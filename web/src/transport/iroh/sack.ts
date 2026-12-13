// Selective acknowledgements for ReliableStream. The receiver keeps packets that arrive after a gap,
// hands them on in order once the gap fills, and answers each packet with where it is:
//
// ACK [1][stream u32][next seq wanted u32][bitmap, 0-32 bytes]
//
// Bit i of the bitmap (most significant bit of byte i>>3 first) says packet `next + 1 + i` arrived,
// so the sender sends again only what is missing. An ACK without a bitmap (9 bytes, from older
// versions) is plain cumulative and still works: the sender then waits for its timer to find holes.

export const ACK = 1;
export const ACK_HEAD = 9;
/** Up to 256 packets past the first gap are reported. */
export const MAX_SACK_BYTES = 32;

export interface Ack {
  stream: number;
  next: number;
  /** Sequence numbers past `next` that arrived. */
  sacked: number[];
}

export function encodeAck(stream: number, next: number, have: (seq: number) => boolean, span: number): Uint8Array {
  const bytes = Math.min(MAX_SACK_BYTES, Math.ceil(Math.max(0, span) / 8));
  const out = new Uint8Array(ACK_HEAD + bytes);
  const v = new DataView(out.buffer);
  out[0] = ACK;
  v.setUint32(1, stream);
  v.setUint32(5, next);
  for (let i = 0; i < bytes * 8; i++) if (have(next + 1 + i)) out[ACK_HEAD + (i >> 3)] |= 0x80 >> (i & 7);
  return out;
}

export function decodeAck(d: Uint8Array): Ack | undefined {
  if (d[0] !== ACK || d.length < ACK_HEAD) return undefined;
  const v = new DataView(d.buffer, d.byteOffset, d.length);
  const next = v.getUint32(5);
  const sacked: number[] = [];
  const bytes = Math.min(MAX_SACK_BYTES, d.length - ACK_HEAD);
  for (let i = 0; i < bytes * 8; i++) if (d[ACK_HEAD + (i >> 3)] & (0x80 >> (i & 7))) sacked.push(next + 1 + i);
  return { stream: v.getUint32(1), next, sacked };
}

/** The receiving side of one stream: packets in, packets out in order, each at most once. */
export class Reorder {
  /** The first sequence number not yet handed on. */
  expected = 0;
  private held = new Map<number, Uint8Array>();
  private highest = -1;

  /** `limit`: how far past the first gap packets are kept (the rest are dropped and sent again). */
  constructor(private readonly limit: number) {}

  /** Takes one packet; returns the packets that are now in order (none for a repeat or a gap). */
  take(seq: number, packet: Uint8Array): Uint8Array[] {
    if (seq < this.expected || seq >= this.expected + this.limit || this.held.has(seq)) return [];
    if (seq !== this.expected) {
      this.held.set(seq, packet);
      this.highest = Math.max(this.highest, seq);
      return [];
    }
    const out = [packet];
    this.expected++;
    for (let p; (p = this.held.get(this.expected)); this.expected++) {
      this.held.delete(this.expected);
      out.push(p);
    }
    return out;
  }

  /** What to tell the sender of stream `stream`. */
  ack(stream: number): Uint8Array {
    const span = this.held.size ? this.highest - this.expected : 0;
    return encodeAck(stream, this.expected, (s) => this.held.has(s), span);
  }

  /** Packets kept past a gap. */
  get waiting() {
    return this.held.size;
  }
}
