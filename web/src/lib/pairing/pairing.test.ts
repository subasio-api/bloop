import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import { initSync, Pake } from '../../pake/pkg/bloop_pake.js';
import { base32Decode, base32Encode } from './base32.ts';
import { codeContext, codePassword, codeTopic, formatCode, generateCode, parseCode, type PairCode } from './code.ts';
import { CodePairing, PairError, ScannedQr, ShowQr, signerFromSeed, type Signer } from './exchange.ts';
import { safetyNumber, showSafetyNumber } from './safety.ts';

beforeAll(() => {
  initSync({ module: readFileSync(resolve(__dirname, '../../pake/pkg/bloop_pake_bg.wasm')) });
});

const device = (): Signer => signerFromSeed(crypto.getRandomValues(new Uint8Array(32)));
const start = (c: PairCode) => new CodePairing(new Pake(codePassword(c), codeContext(c)));
const failsWith = (p: Promise<unknown>, code: string) =>
  expect(p).rejects.toSatisfy((e) => e instanceof PairError && e.code === code);

describe('pairing code', () => {
  it('reads what it writes and what people type', () => {
    for (let i = 0; i < 50; i++) {
      const c = generateCode();
      expect(parseCode(formatCode(c))).toEqual(c);
      expect(parseCode(formatCode(c).toUpperCase().replaceAll('-', ' '))).toEqual(c);
    }
    expect(formatCode(parseCode(' 007 Acorn,  amber ')!)).toBe('7-acorn-amber');
  });

  it('refuses what cannot be a code', () => {
    for (const bad of ['', '7-acorn', '0-acorn-amber', '1000-acorn-amber', '7-acorn-zzz', 'x-acorn-amber', '7-acorn-amber-x'])
      expect(parseCode(bad), bad).toBeUndefined();
  });

  it('takes its topic from the number only, and binds SPAKE2 to it', () => {
    const [a, b, c] = ['7-acorn-amber', '7-apple-arrow', '8-acorn-amber'].map((s) => parseCode(s)!);
    expect(codeTopic(a)).toEqual(codeTopic(b));
    expect(codeTopic(a)).not.toEqual(codeTopic(c));
    expect(codePassword(a)).toBe('acorn-amber');
    expect(codeContext(a)).toBe('bloop/pair/v1/code/7');
  });
});

describe('base32', () => {
  it('round trips every length and refuses what is not canonical', () => {
    for (let n = 0; n < 70; n++) {
      const bytes = crypto.getRandomValues(new Uint8Array(n));
      expect(base32Decode(base32Encode(bytes))).toEqual(bytes);
    }
    expect(base32Encode(new TextEncoder().encode('foobar'))).toBe('MZXW6YTBOI');
    for (const bad of ['mzxw6ytboi', 'MZXW6YTBO1', 'A', 'MZXW6YTBOJ', 'MZX'])
      expect(base32Decode(bad), bad).toBeUndefined();
  });
});

describe('short-code pairing', () => {
  async function pair(codeA: PairCode, codeB: PairCode, alice = device(), bob = device()) {
    const [a, b] = [start(codeA), start(codeB)];
    const [ea, eb] = [await a.receive(b.message, alice), await b.receive(a.message, bob)];
    return { alice, bob, finishA: ea.finish(eb.message), finishB: eb.finish(ea.message) };
  }

  it('gives both devices the same 256-bit secret and each other key', async () => {
    const code = generateCode();
    const { alice, bob, finishA, finishB } = await pair(code, code);
    const [a, b] = [await finishA, await finishB];
    expect(a.pairSecret).toHaveLength(32);
    expect(a.pairSecret).toEqual(b.pairSecret);
    expect(a.peer).toEqual(bob.publicKey);
    expect(b.peer).toEqual(alice.publicKey);
    expect(safetyNumber(alice.publicKey, a.peer)).toBe(safetyNumber(bob.publicKey, b.peer));
  });

  it('fails on both sides with a wrong code', async () => {
    const code = parseCode('7-acorn-amber')!;
    const { finishA, finishB } = await pair(code, parseCode('7-acorn-apple')!);
    // Both checked at once: one waited for after the other may reject unhandled meanwhile.
    await Promise.all([failsWith(finishA, 'WrongCode'), failsWith(finishB, 'WrongCode')]);
  });

  it('refuses its own messages coming back', async () => {
    const code = generateCode();
    const me = device();
    const a = start(code);
    await failsWith(a.receive(a.message, me), 'Reflected');
    const b = start(code);
    const e = await b.receive(start(code).message, me);
    await failsWith(e.finish(e.message), 'WrongCode'); // sealed under the other direction's key
  });
});

describe('QR pairing', () => {
  it('pairs, and the scanner insists on the device in the code', async () => {
    const [shower, scanner, mallory] = [device(), device(), device()];
    const shown = new ShowQr(shower.publicKey);
    expect(shown.payload).toMatch(/^BLOOP1[A-Z2-7]{103}$/);
    const scanned = ScannedQr.parse(` ${shown.payload}\n`);
    expect(scanned.topic).toEqual(shown.topic);
    const [show, scan] = [await shown.exchange(shower), await scanned.exchange(scanner)];
    const [a, b] = [await show.finish(scan.message), await scan.finish(show.message)];
    expect(a.pairSecret).toEqual(b.pairSecret);
    expect(b.peer).toEqual(shower.publicKey);
    // Mallory saw the code over a shoulder and answers in the shower's place.
    const fake = await shown.exchange(mallory);
    await failsWith((await scanned.exchange(scanner)).finish(fake.message), 'WrongDevice');
  });

  it('refuses codes that are not ours and tampered messages', async () => {
    for (const bad of ['', 'BLOOP2AAAA', 'BLOOP1' + 'A'.repeat(50), 'https://example.com'])
      expect(() => ScannedQr.parse(bad)).toThrow(PairError);
    const shower = device();
    const shown = new ShowQr(shower.publicKey);
    const show = await shown.exchange(shower);
    const tampered = show.message.slice();
    tampered[20] ^= 1;
    const scan = await ScannedQr.parse(shown.payload).exchange(device());
    await failsWith(scan.finish(tampered), 'WrongCode');
    await failsWith(scan.finish(new Uint8Array(5)), 'WrongCode');
  });
});

describe('safety number', () => {
  it('matches the pinned answer from net/ in either order', () => {
    const one = signerFromSeed(new Uint8Array(32).fill(1)).publicKey;
    const two = signerFromSeed(new Uint8Array(32).fill(2)).publicKey;
    expect(safetyNumber(one, two)).toBe('298517');
    expect(safetyNumber(two, one)).toBe('298517');
    expect(showSafetyNumber('042917')).toBe('042 917');
  });
});
