import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { ed25519 } from '@noble/curves/ed25519.js';
import { bytesToHex, hexToBytes } from '@noble/hashes/utils.js';
import { describe, expect, it } from 'vitest';
import {
  SEALED_LEN,
  dayOf,
  decodeRecord,
  encodeRecord,
  incomingSlot,
  openRecord,
  outgoingSlot,
  sealRecord,
} from './rendezvous.ts';

const key = (seed: number) => bytesToHex(ed25519.getPublicKey(new Uint8Array(32).fill(seed)));
const [ME, YOU, THIRD] = [key(1), key(2), key(3)];
const SECRET = new Uint8Array(32).fill(9);
const DAY = 20_795;

describe('rendezvous slots', () => {
  it('both sides derive the same slot for one direction', () => {
    const mine = outgoingSlot(SECRET, ME, YOU, DAY);
    const theirs = incomingSlot(SECRET, YOU, ME, DAY);
    expect(theirs.author).toBe(mine.author);
    expect(bytesToHex(theirs.slotKey)).toBe(bytesToHex(mine.slotKey));
    expect(bytesToHex(theirs.sealKey)).toBe(bytesToHex(mine.sealKey));
  });

  it('is new every day, per direction, per pair and per secret, so slots do not link to each other', () => {
    const base = outgoingSlot(SECRET, ME, YOU, DAY).author;
    const others = [
      outgoingSlot(SECRET, ME, YOU, DAY + 1).author,
      incomingSlot(SECRET, ME, YOU, DAY).author,
      outgoingSlot(SECRET, ME, THIRD, DAY).author,
      outgoingSlot(new Uint8Array(32).fill(8), ME, YOU, DAY).author,
    ];
    expect(new Set([base, ...others]).size).toBe(5);
    expect(base).toMatch(/^[0-9a-f]{64}$/);
  });

  it('turns a time into a day', () => {
    expect(dayOf(Date.UTC(1970, 0, 2) + 5)).toBe(1);
    expect(dayOf(1_796_700_000_000)).toBe(DAY);
  });
});

describe('sealed records', () => {
  it('open for the reader, and are always the same size', async () => {
    const out = outgoingSlot(SECRET, ME, YOU, DAY);
    const sealed = await sealRecord(out, { published: 1_796_700_000 });
    expect(sealed.length).toBe(SEALED_LEN);
    expect(await openRecord(incomingSlot(SECRET, YOU, ME, DAY), sealed)).toEqual({ published: 1_796_700_000 });
    expect((await sealRecord(out, { published: 0 })).length).toBe(SEALED_LEN);
  });

  it('are 888 bytes with or without a knock, so a knock leaks nothing (H2)', async () => {
    expect(SEALED_LEN).toBe(888);
    const out = outgoingSlot(SECRET, ME, YOU, DAY);
    const reader = incomingSlot(SECRET, YOU, ME, DAY);
    for (const record of [
      { published: 1_796_700_000 },
      { published: 1_796_700_000, knock: 0 },
      { published: 1_796_700_000, knock: 1_796_700_123 },
      { published: 0, knock: Number.MAX_SAFE_INTEGER },
    ]) {
      const sealed = await sealRecord(out, record);
      expect(sealed.length, JSON.stringify(record)).toBe(888);
      expect(await openRecord(reader, sealed)).toEqual(record);
    }
  });

  it('are different each time (a fresh nonce) but say the same', async () => {
    const out = outgoingSlot(SECRET, ME, YOU, DAY);
    const [a, b] = [await sealRecord(out, { published: 5 }), await sealRecord(out, { published: 5 })];
    expect(bytesToHex(a)).not.toBe(bytesToHex(b));
  });

  it('do not open in another day, direction, pair or after any change', async () => {
    const out = outgoingSlot(SECRET, ME, YOU, DAY);
    const sealed = await sealRecord(out, { published: 5 });
    for (const wrong of [
      incomingSlot(SECRET, YOU, ME, DAY + 1),
      outgoingSlot(SECRET, YOU, ME, DAY),
      incomingSlot(SECRET, THIRD, ME, DAY),
      incomingSlot(new Uint8Array(32).fill(7), YOU, ME, DAY),
    ])
      expect(await openRecord(wrong, sealed)).toBeUndefined();
    const reader = incomingSlot(SECRET, YOU, ME, DAY);
    const flipped = sealed.slice();
    flipped[20] ^= 1;
    expect(await openRecord(reader, flipped)).toBeUndefined();
    expect(await openRecord(reader, sealed.slice(1))).toBeUndefined();
  });
});

describe('plain records', () => {
  it('are padded to one length and read back', () => {
    const plain = encodeRecord({ published: 1_796_700_000 });
    expect(plain.length).toBe(860);
    expect(decodeRecord(plain)).toEqual({ published: 1_796_700_000 });
  });

  it('refuse a wrong format, loose padding and a short body', () => {
    const good = encodeRecord({ published: 7 });
    const wrongFormat = good.slice();
    wrongFormat[2] = 2;
    const loose = good.slice();
    loose[500] = 1;
    const short = good.slice();
    short[1] = 4;
    for (const bad of [wrongFormat, loose, short, good.slice(1)]) expect(decodeRecord(bad)).toBeUndefined();
  });

  it('carry a 1-on-1 knock, and refuse a bad one', () => {
    const plain = encodeRecord({ published: 9, knock: 1_796_699_940 });
    expect(decodeRecord(plain)).toEqual({ published: 9, knock: 1_796_699_940 });
    const wrongTag = plain.slice();
    wrongTag[2 + 13] = 2;
    const cut = plain.slice();
    cut[1] = 21; // the knock's last byte left out of the body
    cut[2 + 21] = 0;
    const trailing = plain.slice();
    trailing[1] = 23; // one byte past the knock
    for (const bad of [wrongTag, cut, trailing]) expect(decodeRecord(bad)).toBeUndefined();
  });
});

describe('Rust interop', () => {
  // Written here, read by `net/tests/rendezvous_web.rs` and a test in `net/src/nostr.rs`: a record sealed
  // by this code must open in Rust, in the slot Rust derives. Delete the file to write a new one.
  const path = resolve(__dirname, '../../../net/tests/fixtures/rendezvous_web.txt');
  it('writes a record for the Rust side to open', async () => {
    if (existsSync(path)) return;
    const out = outgoingSlot(SECRET, ME, YOU, DAY);
    const sealed = await sealRecord(out, { published: 1_796_700_000 });
    writeFileSync(
      path,
      [
        '# Written by web/src/lib/rendezvous.test.ts; read by net/tests/rendezvous_web.rs and net/src/nostr.rs',
        'pair_secret=' + bytesToHex(SECRET),
        `sender=${ME}`,
        `reader=${YOU}`,
        `day=${DAY}`,
        'published=1796700000',
        'slot=' + bytesToHex(out.slotKey),
        'author=' + out.author,
        'sealed=' + bytesToHex(sealed),
        '',
      ].join('\n'),
    );
  });

  // Item 27: a 1-on-1 knock each way. `knock_web.txt` is written here (when missing) and read by
  // `net/tests/rendezvous_web.rs`; `knock_rust.txt` is written there and read here.
  const fixtures = resolve(__dirname, '../../../net/tests/fixtures');
  const read = (name: string) =>
    Object.fromEntries(
      readFileSync(resolve(fixtures, name), 'utf8')
        // A Windows checkout may have turned the line ends into CRLF.
        .split(/\r?\n/)
        .filter((l) => l && !l.startsWith('#'))
        .map((l) => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1)]),
    );
  it('writes a knock for the Rust side to open', async () => {
    const file = resolve(fixtures, 'knock_web.txt');
    if (existsSync(file)) return;
    const sealed = await sealRecord(outgoingSlot(SECRET, ME, YOU, DAY), { published: 1_796_700_000, knock: 1_796_699_900 });
    const lines = [`pair_secret=${bytesToHex(SECRET)}`, `sender=${ME}`, `reader=${YOU}`, `day=${DAY}`];
    writeFileSync(
      file,
      ['# Written by web/src/lib/rendezvous.test.ts; read by net/tests/rendezvous_web.rs', ...lines]
        .concat(['published=1796700000', 'knock=1796699900', 'sealed=' + bytesToHex(sealed), ''])
        .join('\n'),
    );
  });

  it('reads the knock in a full record sealed by the Rust side', async () => {
    const f = read('knock_rust.txt');
    const slot = incomingSlot(hexToBytes(f.pair_secret), f.reader, f.sender, Number(f.day));
    const record = await openRecord(slot, hexToBytes(f.sealed));
    expect(record).toEqual({ published: Number(f.published), knock: Number(f.knock) });
  });
});
