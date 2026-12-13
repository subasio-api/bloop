import { describe, expect, it } from 'vitest';
import { DATA_OVERHEAD, Opener, Stream, appBase, deriveTransferKey } from '../lib/appCrypto.ts';
import { ahead, dataSealer } from './sealed.ts';

const key = async () =>
  deriveTransferKey(await appBase(new Uint8Array(32).fill(7)), 'a', 'b', new Uint8Array(16));

describe('a sealed chunk', () => {
  it('carries the transfer tag and opens in order with the other side of the key', async () => {
    const k = await key();
    const seal = dataSealer(k, 0, Uint8Array.of(1, 2, 3, 4));
    const opener = new Opener(k, 0, Stream.data);
    // Both started before either finishes, as the worker does.
    const frames = await Promise.all([seal(Uint8Array.of(5, 6)), seal(Uint8Array.of(7))]);
    expect(frames[0].subarray(0, 4)).toEqual(Uint8Array.of(1, 2, 3, 4));
    expect(frames[0].length).toBe(2 + DATA_OVERHEAD);
    expect(await opener.open(frames[0].subarray(4))).toEqual(Uint8Array.of(5, 6));
    expect(await opener.open(frames[1].subarray(4))).toEqual(Uint8Array.of(7));
    await expect(opener.open(frames[1].subarray(4))).rejects.toThrow('replayed');
  });

  it('seals packed chunks in the order they came, however long each took to pack', async () => {
    const k = await key();
    // The first chunk takes longest to pack.
    const pack = async (c: Uint8Array) => {
      await new Promise((r) => setTimeout(r, c[0] === 0 ? 20 : 1));
      return Uint8Array.of(9, ...c);
    };
    const seal = dataSealer(k, 0, Uint8Array.of(1, 2, 3, 4), pack);
    const frames = await Promise.all([0, 1, 2].map((i) => seal(Uint8Array.of(i))));
    const opener = new Opener(k, 0, Stream.data, true);
    for (const [i, f] of frames.entries()) expect(await opener.open(f.subarray(4))).toEqual(Uint8Array.of(9, i));
  });

  it('as file chunks, refuses one that comes after a missing one', async () => {
    const k = await key();
    const seal = dataSealer(k, 0, Uint8Array.of(1, 2, 3, 4));
    const frames = await Promise.all([0, 1, 2].map((i) => seal(Uint8Array.of(i))));
    const opener = new Opener(k, 0, Stream.data, true);
    await opener.open(frames[0].subarray(4));
    await expect(opener.open(frames[2].subarray(4))).rejects.toThrow('missing');
    expect(await opener.open(frames[1].subarray(4))).toEqual(Uint8Array.of(1));
  });
});

async function* count(n: number) {
  for (let i = 0; i < n; i++) yield i;
}

describe('ahead', () => {
  it('keeps order, and never runs more than asked', async () => {
    let running = 0;
    let most = 0;
    const slowFirst = async (i: number) => {
      most = Math.max(most, ++running);
      await new Promise((r) => setTimeout(r, i % 3 === 0 ? 10 : 1));
      running--;
      return i;
    };
    const out: number[] = [];
    for await (const i of ahead(count(10), slowFirst, 3)) out.push(i);
    expect(out).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    expect(most).toBe(3);
  });

  it('can be left early, even with failures still on the way', async () => {
    const f = async (i: number) => {
      if (i > 0) throw new Error('late failure');
      return i;
    };
    for await (const i of ahead(count(10), f, 3)) {
      expect(i).toBe(0);
      break;
    }
    await new Promise((r) => setTimeout(r, 5));
  });

  it('passes on a failure that is reached', async () => {
    const f = async (i: number) => {
      if (i === 1) throw new Error('bad chunk');
      return i;
    };
    const read = async () => {
      const results = ahead(count(3), f);
      while (!(await results.next()).done) continue;
    };
    await expect(read()).rejects.toThrow('bad chunk');
  });
});
