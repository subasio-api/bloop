import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { bytesToHex, hexToBytes } from '@noble/hashes/utils.js';
import { beforeAll, describe, expect, it } from 'vitest';
import * as wasm from '../filelayer/pkg/bloop_file_layer_wasm.js';
import { CHUNK_LEN, Suite } from './fileLayer.ts';

// Shared test vectors with `filelayer/` (see the header of filelayer/tests/vectors.rs): the Rust
// side writes file_rust.txt, this test writes file_web.txt, and both sides check both files the
// same way. Delete a file to have its writer make a fresh one.
const fixtures = resolve(__dirname, '../../../filelayer/tests/fixtures');
const KEY = Uint8Array.from({ length: 32 }, (_, i) => i);
const SUITES = [
  ['aes', Suite.aes256Gcm],
  ['xchacha', Suite.xchacha20Poly1305],
] as const;
const ENTRIES = [
  { path: ['a.txt'], size: 2_000_000n, isFolder: false },
  { path: ['docs'], size: 0n, isFolder: true },
  { path: ['docs', 'b.pdf'], size: 20n, isFolder: false },
  { path: ['docs', 'empty'], size: 0n, isFolder: true },
];

/** The plain bytes the vectors carry: the same function as in the Rust test. */
function pattern(seed: number, len: number): Uint8Array {
  return Uint8Array.from({ length: len }, (_, i) => (Math.imul(i, 131) + seed * 17) & 255);
}

function joined(parts: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) out.set(p, (at += p.length) - p.length);
  return out;
}

const earlier = () =>
  joined([wasm.chunkHash(pattern(2, CHUNK_LEN)), wasm.chunkHash(pattern(3, CHUNK_LEN))]);

function read(name: string): Record<string, string> {
  const lines = readFileSync(resolve(fixtures, name), 'utf8').split(/\r?\n/);
  return Object.fromEntries(
    lines
      .filter((l) => l && !l.startsWith('#'))
      .map((l) => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1)]),
  );
}

const frames = (line: string) => line.split(',').map(hexToBytes);

/** Opens every frame of file `file` after `kept`; throws the file layer's error name. */
function openAll(file: bigint, kept: Uint8Array, sealed: Uint8Array[]) {
  const opener = new wasm.FileOpener(KEY, file, kept);
  const plain: Uint8Array[] = [];
  for (const frame of sealed) {
    const data = opener.open(frame);
    if (data) plain.push(data);
  }
  const summary = opener.finish();
  return {
    plain: joined(plain),
    chunks: summary.chunks,
    len: summary.len,
    digest: bytesToHex(summary.digest),
  };
}

const errorOf = (run: () => unknown) => {
  try {
    run();
  } catch (e) {
    return (e as Error).message;
  }
  return 'opened';
};

/** Everything both sides check on one fixture. */
function check(fixture: Record<string, string>) {
  expect(fixture.key).toBe(bytesToHex(KEY));
  for (const [name, suite] of SUITES) {
    const whole = frames(fixture[`${name}.whole`]);
    expect(
      whole.every((f) => f[1] === suite),
      `${name}: cipher byte`,
    ).toBe(true);
    expect(openAll(0n, new Uint8Array(), whole)).toMatchObject({
      plain: pattern(1, 700),
      chunks: 1n,
      len: 700n,
    });
    expect(openAll(1n, new Uint8Array(), frames(fixture[`${name}.empty`])).chunks).toBe(0n);

    const resumed = frames(fixture[`${name}.resumed`]);
    expect(openAll(5n, earlier(), resumed)).toEqual({
      plain: pattern(4, 300),
      chunks: 3n,
      len: BigInt(2 * CHUNK_LEN + 300),
      digest: fixture[`${name}.resumed.digest`],
    });

    // Tampering: a changed byte, another file's number, a missing end, frames out of order,
    // another file's end frame, or other kept chunks are all refused.
    const changed = whole.map((f) => f.slice());
    changed[0][changed[0].length - 1] ^= 1;
    const none = new Uint8Array();
    expect(errorOf(() => openAll(0n, none, changed))).toBe('Refused');
    expect(errorOf(() => openAll(9n, none, whole))).toBe('Refused');
    expect(errorOf(() => openAll(0n, none, whole.slice(0, 1)))).toBe('Truncated');
    expect(errorOf(() => openAll(0n, none, [whole[1], whole[0]]))).toBe('Refused');
    expect(errorOf(() => openAll(0n, none, [whole[0], frames(fixture[`${name}.empty`])[0]]))).toBe(
      'Refused',
    );
    const other = joined([
      wasm.chunkHash(pattern(2, CHUNK_LEN)),
      wasm.chunkHash(pattern(2, CHUNK_LEN)),
    ]);
    expect(errorOf(() => openAll(5n, other, resumed))).toBe('Mismatch');

    const reader = new wasm.ManifestReader(KEY);
    const entries = [];
    for (const frame of frames(fixture[`${name}.manifest`])) {
      reader.open(frame);
      for (let e = reader.nextEntry(); e; e = reader.nextEntry()) {
        entries.push({ path: e.path, size: e.size, isFolder: e.isFolder });
      }
    }
    expect(reader.isComplete()).toBe(true);
    expect(reader.finish()).toBe(4n);
    expect(entries).toEqual(ENTRIES);
    expect(errorOf(() => new wasm.ManifestReader(KEY).open(whole[0]))).toBe('Refused');
  }
}

function sealFixture(): string {
  const line = (sealed: Uint8Array[]) => sealed.map(bytesToHex).join(',');
  let out =
    '# Written by web/src/transfer/fileLayer.test.ts (the WebAssembly build); read there and by filelayer/tests/vectors.rs\n';
  out += `key=${bytesToHex(KEY)}\n`;
  for (const [name, suite] of SUITES) {
    const whole = new wasm.FileSealer(KEY, 0n, suite, new Uint8Array());
    out += `${name}.whole=${line([whole.sealChunk(pattern(1, 700)), whole.finish()])}\n`;
    out += `${name}.empty=${line([new wasm.FileSealer(KEY, 1n, suite, new Uint8Array()).finish()])}\n`;
    const resumer = new wasm.FileSealer(KEY, 5n, suite, earlier());
    expect(resumer.nextIndex()).toBe(2n);
    const resumed = [resumer.sealChunk(pattern(4, 300)), resumer.finish()];
    out += `${name}.resumed=${line(resumed)}\n`;
    out += `${name}.resumed.digest=${openAll(5n, earlier(), resumed).digest}\n`;
    const writer = new wasm.ManifestWriter(KEY, suite);
    for (const e of ENTRIES) {
      if (e.isFolder) writer.addFolder(e.path);
      else writer.addFile(e.path, e.size);
    }
    writer.finish();
    const sealed = [];
    for (let f = writer.nextFrame(); f; f = writer.nextFrame()) sealed.push(f);
    out += `${name}.manifest=${line(sealed)}\n`;
  }
  return out;
}

describe('the file layer matches filelayer/ (Rust)', () => {
  beforeAll(() => {
    wasm.initSync({
      module: readFileSync(resolve(__dirname, '../filelayer/pkg/bloop_file_layer_wasm_bg.wasm')),
    });
  });

  it('opens the frames the Rust side sealed, and refuses them changed', () => {
    check(read('file_rust.txt'));
  });

  it('writes (when missing) a fixture whose frames open the same way', () => {
    const path = resolve(fixtures, 'file_web.txt');
    if (!existsSync(path)) writeFileSync(path, sealFixture());
    check(read('file_web.txt'));
  });

  it('seals a file of several chunks with fresh nonces and opens it, picking XChaCha20 by itself', () => {
    const key = wasm.randomFileKey();
    expect(key).toHaveLength(32);
    const data = pattern(7, 2 * CHUNK_LEN + 12345);
    const sealer = new wasm.FileSealer(key, 3n, Suite.best, new Uint8Array());
    const sealed = [];
    for (let at = 0; at < data.length; at += CHUNK_LEN)
      sealed.push(sealer.sealChunk(data.subarray(at, at + CHUNK_LEN)));
    sealed.push(sealer.finish());
    expect(sealed[0][1]).toBe(Suite.xchacha20Poly1305);
    const again = new wasm.FileSealer(key, 3n, Suite.best, new Uint8Array()).sealChunk(
      data.subarray(0, CHUNK_LEN),
    );
    expect(bytesToHex(again)).not.toBe(bytesToHex(sealed[0]));
    const opener = new wasm.FileOpener(key, 3n, new Uint8Array());
    const plain = sealed.map((f) => opener.open(f)).filter((d): d is Uint8Array => d !== undefined);
    expect(joined(plain)).toEqual(data);
    expect(opener.finish().len).toBe(BigInt(data.length));
  });

  it('refuses a bad key, a bad hash list, an unknown cipher, a sealer after its end and a bad name', () => {
    const none = new Uint8Array();
    expect(errorOf(() => new wasm.FileSealer(new Uint8Array(31), 0n, 0, none))).toBe('BadKey');
    expect(errorOf(() => new wasm.FileOpener(KEY, 0n, new Uint8Array(33)))).toBe('BadHashes');
    expect(errorOf(() => new wasm.FileSealer(KEY, 0n, 9, none))).toBe('BadSuite');
    const sealer = new wasm.FileSealer(KEY, 0n, 0, none);
    sealer.finish();
    expect(errorOf(() => sealer.sealChunk(pattern(1, 10)))).toBe('AfterEnd');
    expect(errorOf(() => sealer.sealChunk(new Uint8Array()))).toBe('AfterEnd');
    expect(errorOf(() => new wasm.FileSealer(KEY, 0n, 0, none).sealChunk(new Uint8Array()))).toBe(
      'BadLength',
    );
    expect(errorOf(() => new wasm.ManifestWriter(KEY, 0).addFile(['..'], 1n))).toBe('BadManifest');
  });
});
