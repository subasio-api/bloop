import { describe, expect, it } from 'vitest';
import { ACK, MAX_SACK_BYTES, Reorder, decodeAck, encodeAck } from './sack.ts';

const pkt = (n: number) => Uint8Array.of(n);

describe('selective acknowledgements', () => {
  it('round-trips where the receiver is and what it holds past the gap', () => {
    const held = new Set([12, 13, 20, 41]);
    const d = encodeAck(77, 11, (s) => held.has(s), 41 - 11);
    expect(d[0]).toBe(ACK);
    expect(decodeAck(d)).toEqual({ stream: 77, next: 11, sacked: [12, 13, 20, 41] });
  });

  it('reads a plain cumulative acknowledgement from an older version', () => {
    const d = new Uint8Array(9);
    d[0] = ACK;
    new DataView(d.buffer).setUint32(1, 5);
    new DataView(d.buffer).setUint32(5, 3);
    expect(decodeAck(d)).toEqual({ stream: 5, next: 3, sacked: [] });
  });

  it('reports at most 256 packets past the gap', () => {
    const d = encodeAck(1, 0, () => true, 10_000);
    expect(d.length).toBe(9 + MAX_SACK_BYTES);
    expect(decodeAck(d)!.sacked.length).toBe(MAX_SACK_BYTES * 8);
  });

  it('rejects what is not an acknowledgement', () => {
    expect(decodeAck(Uint8Array.of(0, 1, 2))).toBeUndefined();
    expect(decodeAck(Uint8Array.of(ACK, 1, 2))).toBeUndefined();
  });
});

describe('Reorder', () => {
  it('keeps packets past a gap and hands them on in order once it fills, each once', () => {
    const r = new Reorder(16);
    expect(r.take(0, pkt(0))).toEqual([pkt(0)]);
    expect(r.take(2, pkt(2))).toEqual([]);
    expect(r.take(3, pkt(3))).toEqual([]);
    expect(r.take(3, pkt(3))).toEqual([]); // repeat
    expect(decodeAck(r.ack(9))!).toEqual({ stream: 9, next: 1, sacked: [2, 3] });
    expect(r.take(1, pkt(1))).toEqual([pkt(1), pkt(2), pkt(3)]);
    expect(r.take(2, pkt(2))).toEqual([]); // old repeat
    expect(r.waiting).toBe(0);
    expect(decodeAck(r.ack(9))!).toEqual({ stream: 9, next: 4, sacked: [] });
  });

  it('drops what is too far ahead, so a sender can never fill its memory', () => {
    const r = new Reorder(4);
    expect(r.take(4, pkt(4))).toEqual([]);
    expect(r.waiting).toBe(0);
    expect(r.take(3, pkt(3))).toEqual([]);
    expect(r.waiting).toBe(1);
  });
});
