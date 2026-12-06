import { describe, expect, it } from 'vitest';
import {
  Opener,
  Sealer,
  Stream,
  appBase,
  deriveAppKey,
  deriveTransferKey,
  nonce,
  safetyFruits,
  safetyHash,
  safetyNumber,
} from './appCrypto.ts';

const pake = new Uint8Array(32).fill(9);
const text = (s: string) => new TextEncoder().encode(s);

describe('app-layer keys', () => {
  it('both devices derive the same key, whichever order the identities are given', async () => {
    const base = await appBase(pake);
    const k1 = await deriveAppKey(base, 'aa', 'bb');
    const k2 = await deriveAppKey(base, 'bb', 'aa');
    const frame = await new Sealer(k1, 0, Stream.ctrl).seal(text('hello'));
    expect(new TextDecoder().decode(await new Opener(k2, 0, Stream.ctrl).open(frame))).toBe('hello');
  });

  it('a different PAKE key or a different identity gives a key that cannot open it', async () => {
    const k = await deriveAppKey(await appBase(pake), 'aa', 'bb');
    const frame = await new Sealer(k, 0, Stream.ctrl).seal(text('secret'));
    const otherPake = await deriveAppKey(await appBase(new Uint8Array(32).fill(1)), 'aa', 'bb');
    const otherId = await deriveAppKey(await appBase(pake), 'aa', 'cc');
    await expect(new Opener(otherPake, 0, Stream.ctrl).open(frame)).rejects.toThrow();
    await expect(new Opener(otherId, 0, Stream.ctrl).open(frame)).rejects.toThrow();
  });

  it('every transfer gets its own key', async () => {
    const base = await appBase(pake);
    const a = await deriveTransferKey(base, 'aa', 'bb', new Uint8Array(16).fill(1));
    const b = await deriveTransferKey(base, 'aa', 'bb', new Uint8Array(16).fill(2));
    const frame = await new Sealer(a, 0, Stream.data).seal(text('chunk'));
    await expect(new Opener(b, 0, Stream.data).open(frame)).rejects.toThrow();
    expect(await new Opener(a, 0, Stream.data).open(frame)).toEqual(text('chunk'));
  });
});

describe('nonces', () => {
  it('never repeat within a sealer, and differ by direction and stream', async () => {
    const k = await deriveAppKey(await appBase(pake), 'aa', 'bb');
    const s = new Sealer(k, 0, Stream.data);
    const seen = new Set<string>();
    for (let i = 0; i < 500; i++) {
      const f = await s.seal(text('x'));
      seen.add(Array.from(f.slice(0, 8)).join());
    }
    expect(seen.size).toBe(500);
    const hex = (n: Uint8Array) => Array.from(n).join();
    expect(new Set([hex(nonce(0, 1, 5)), hex(nonce(1, 1, 5)), hex(nonce(0, 2, 5))]).size).toBe(3);
  });

  it('the same plaintext never gives the same ciphertext twice', async () => {
    const k = await deriveAppKey(await appBase(pake), 'aa', 'bb');
    const s = new Sealer(k, 0, Stream.ctrl);
    const a = await s.seal(text('same'));
    const b = await s.seal(text('same'));
    expect(a).not.toEqual(b);
  });
});

describe('tampering', () => {
  it('refuses a flipped bit, a truncated frame, and the wrong stream or direction', async () => {
    const k = await deriveAppKey(await appBase(pake), 'aa', 'bb');
    const frame = await new Sealer(k, 0, Stream.ctrl).seal(text('pay 10'));
    const flipped = frame.slice();
    flipped[flipped.length - 1] ^= 1;
    await expect(new Opener(k, 0, Stream.ctrl).open(flipped)).rejects.toThrow();
    await expect(new Opener(k, 0, Stream.ctrl).open(frame.slice(0, 10))).rejects.toThrow();
    await expect(new Opener(k, 0, Stream.data).open(frame)).rejects.toThrow();
    await expect(new Opener(k, 1, Stream.ctrl).open(frame)).rejects.toThrow();
  });

  it('refuses a counter changed on the wire', async () => {
    const k = await deriveAppKey(await appBase(pake), 'aa', 'bb');
    const frame = await new Sealer(k, 0, Stream.ctrl).seal(text('x'));
    frame[7] ^= 1;
    await expect(new Opener(k, 0, Stream.ctrl).open(frame)).rejects.toThrow();
  });

  it('refuses a replayed or reordered frame, and a forged one does not move the counter', async () => {
    const k = await deriveAppKey(await appBase(pake), 'aa', 'bb');
    const s = new Sealer(k, 0, Stream.ctrl);
    const f0 = await s.seal(text('0'));
    const f1 = await s.seal(text('1'));
    const o = new Opener(k, 0, Stream.ctrl);
    const bad = f1.slice();
    bad[bad.length - 1] ^= 1;
    await expect(o.open(bad)).rejects.toThrow();
    expect(await o.open(f1)).toEqual(text('1'));
    await expect(o.open(f1)).rejects.toThrow('replayed');
    await expect(o.open(f0)).rejects.toThrow('replayed');
  });
});

describe('safety code', () => {
  it('is the same on both devices and changes if either identity key changes', () => {
    const h = safetyHash('aa', 'bb');
    expect(safetyHash('bb', 'aa')).toEqual(h);
    expect(safetyFruits(h)).toHaveLength(4);
    expect(safetyNumber(h)).toMatch(/^\d{6}$/);
    expect(safetyNumber(safetyHash('aa', 'cc'))).not.toBe(safetyNumber(h));
    expect(safetyFruits(safetyHash('aa', 'cc'))).not.toEqual(safetyFruits(h));
  });
});
