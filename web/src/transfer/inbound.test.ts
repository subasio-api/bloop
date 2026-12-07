import { describe, expect, it } from 'vitest';
import { Incoming, type Sink } from '../lib/transfer.ts';
import { Inbound } from './inbound.ts';

const sink = {} as Sink;
const file = (id: string, size = 10) =>
  new Incoming({ t: 'file', id, name: id, size, mime: '', hash: '' }, sink, id);
const frame = (...tag: number[]) => new Uint8Array([...tag, 9, 9]);

describe('Inbound', () => {
  it('sorts interleaved chunks into their files by tag', () => {
    const inbound = new Inbound();
    const a = inbound.add(new Uint8Array([1, 1, 1, 1]), file('a'));
    const b = inbound.add(new Uint8Array([2, 2, 2, 2]), file('b'));
    expect(inbound.of(frame(2, 2, 2, 2))).toBe(b);
    expect(inbound.of(frame(1, 1, 1, 1))).toBe(a);
    expect(inbound.of(frame(3, 3, 3, 3))).toBeUndefined();
    expect(inbound.of(new Uint8Array([1]))).toBeUndefined();
  });

  it('ignores the old attempt once a file is offered again, or dropped', () => {
    const inbound = new Inbound();
    inbound.add(new Uint8Array([1, 1, 1, 1]), file('a'));
    inbound.add(new Uint8Array([2, 2, 2, 2]), file('a'));
    expect(inbound.of(frame(1, 1, 1, 1))).toBeUndefined();
    expect(inbound.of(frame(2, 2, 2, 2))).toBeDefined();
    inbound.drop('a');
    expect(inbound.of(frame(2, 2, 2, 2))).toBeUndefined();
  });

  it('knows how many bytes are still on the way', () => {
    const inbound = new Inbound();
    const a = file('a', 10);
    a.received = 4;
    inbound.add(new Uint8Array([1, 1, 1, 1]), a);
    inbound.add(new Uint8Array([2, 2, 2, 2]), file('b', 5));
    expect(inbound.stillToCome()).toBe(11);
    inbound.clear();
    expect(inbound.stillToCome()).toBe(0);
  });
});
