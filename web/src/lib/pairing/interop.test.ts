import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { bytesToHex, hexToBytes } from '@noble/hashes/utils.js';
import { describe, expect, it } from 'vitest';
import { base32Decode } from './base32.ts';
import { codeTopic, parseCode } from './code.ts';
import { QR_PREFIX, ScannedQr, ShowQr, signerFromSeed } from './exchange.ts';
import { safetyNumber } from './safety.ts';

// Pairing between this port and `net/` (see the header of net/tests/interop.rs): the Rust side
// writes pair_rust.txt and checks pair_web.txt, this test does the opposite. Delete a file to have
// its writer make a fresh one.
const fixtures = resolve(__dirname, '../../../../net/tests/fixtures');
const shower = signerFromSeed(new Uint8Array(32).fill(1));
const scanner = signerFromSeed(new Uint8Array(32).fill(2));
const CODES = ['1-acorn-amber', '7-lantern-violet', '999-zebra-yeti'];

function read(name: string): Record<string, string> {
  const lines = readFileSync(resolve(fixtures, name), 'utf8').split(/\r?\n/);
  return Object.fromEntries(
    lines.filter((l) => l && !l.startsWith('#')).map((l) => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1)]),
  );
}

describe('pairing matches net/', () => {
  it('pairs with the QR code and messages the Rust side wrote, as either device', async () => {
    const rust = read('pair_rust.txt');
    const scanned = ScannedQr.parse(rust.payload);
    expect(bytesToHex(scanned.topic)).toBe(rust.topic);
    expect(scanned.shower).toEqual(shower.publicKey);
    // As the scanner: opens what the Rust shower sealed.
    const asScanner = await (await scanned.exchange(scanner)).finish(hexToBytes(rust.show));
    expect(bytesToHex(asScanner.pairSecret)).toBe(rust.secret);
    expect(asScanner.peer).toEqual(shower.publicKey);
    // As the shower of that same code: opens what the Rust scanner sealed.
    const secret = base32Decode(rust.payload.slice(QR_PREFIX.length))!.slice(32);
    const shown = new ShowQr(shower.publicKey, secret);
    expect(shown.payload).toBe(rust.payload);
    const asShower = await (await shown.exchange(shower)).finish(hexToBytes(rust.scan));
    expect(bytesToHex(asShower.pairSecret)).toBe(rust.secret);
    expect(asShower.peer).toEqual(scanner.publicKey);
    expect(safetyNumber(shower.publicKey, scanner.publicKey)).toBe(rust.safety);
    for (const code of CODES) expect(bytesToHex(codeTopic(parseCode(code)!)), code).toBe(rust[`code.${code}`]);
  });

  it('writes (when missing) a fixture that pairs here', async () => {
    const path = resolve(fixtures, 'pair_web.txt');
    if (!existsSync(path)) {
      const shown = new ShowQr(shower.publicKey);
      const scanned = ScannedQr.parse(shown.payload);
      const [show, scan] = [await shown.exchange(shower), await scanned.exchange(scanner)];
      const secret = (await show.finish(scan.message)).pairSecret;
      expect((await scan.finish(show.message)).pairSecret).toEqual(secret);
      const lines = [
        '# Written by web/src/lib/pairing/interop.test.ts; read by net/tests/interop.rs',
        `payload=${shown.payload}`,
        `topic=${bytesToHex(shown.topic)}`,
        `show=${bytesToHex(show.message)}`,
        `scan=${bytesToHex(scan.message)}`,
        `secret=${bytesToHex(secret)}`,
        `safety=${safetyNumber(shower.publicKey, scanner.publicKey)}`,
        ...CODES.map((c) => `code.${c}=${bytesToHex(codeTopic(parseCode(c)!))}`),
      ];
      writeFileSync(path, lines.join('\n') + '\n');
    }
    const web = read('pair_web.txt');
    const paired = await (await ScannedQr.parse(web.payload).exchange(scanner)).finish(hexToBytes(web.show));
    expect(bytesToHex(paired.pairSecret)).toBe(web.secret);
  });
});
