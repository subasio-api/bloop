import { createHash, randomBytes } from 'node:crypto';
import { createWriteStream, mkdtempSync, rmSync, statfsSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { deflateSync } from 'node:zlib';

/**
 * `npm run test:quick -- --no-worker`: the Worker is stopped and rooms meet over the local Nostr
 * relay and tracker. What only the Worker does (relay frames, the self-test echo, the pairing
 * mailbox, its per-address limits) is skipped then, until a W item replaces it.
 */
export const NO_WORKER = process.env.E2E_NO_WORKER === '1';

/** A fresh OS-temp folder, so tests read real files from disk (path-based), never in-memory buffers. */
export const makeTempDir = () => mkdtempSync(join(tmpdir(), 'bloop-e2e-'));

/** Temp folders for one spec file. Call `remove` after each test, so a failure leaves nothing either. */
export function tempDirs() {
  const made: string[] = [];
  return {
    make(): string {
      made.push(makeTempDir());
      return made[made.length - 1];
    },
    remove() {
      for (const dir of made.splice(0))
        rmSync(dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
    },
  };
}

/** Free disk space in GB for the temp folder's drive. */
export function freeGB(): number {
  try {
    const s = statfsSync(tmpdir());
    return (s.bavail * s.bsize) / 1024 ** 3;
  } catch {
    return 0;
  }
}

/** A structurally valid PDF padded with a comment stream to roughly `bytes`. */
export function pdfBytes(bytes: number): Buffer {
  const head = '%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\n';
  const pad = Math.max(0, bytes - head.length - 40);
  const body = Buffer.alloc(pad, 0x25 /* % */);
  for (let i = 79; i < body.length; i += 80) body[i] = 0x0a; // comment lines
  const tail = '\ntrailer<</Root 1 0 R/Size 4>>\n%%EOF\n';
  return Buffer.concat([Buffer.from(head), body, Buffer.from(tail)]);
}

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc32 = (b: Buffer) => {
  let c = 0xffffffff;
  for (const x of b) c = crcTable[(c ^ x) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};
const chunk = (type: string, data: Buffer) => {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const td = Buffer.concat([Buffer.from(type), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(td));
  return Buffer.concat([len, td, crc]);
};

/** A valid 64x64 PNG. */
export function pngBytes(): Buffer {
  const w = 64;
  const raw = Buffer.alloc((w * 3 + 1) * w);
  for (let y = 0; y < w; y++) for (let x = 0; x < w * 3; x++) raw[y * (w * 3 + 1) + 1 + x] = (x * 4 + y * 3) & 0xff;
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(w, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

/** A valid 1x1 JPEG. */
export const jpgBytes = (): Buffer =>
  Buffer.from(
    '/9j/4AAQSkZJRgABAQEASABIAAD/2wBDAP//////////////////////////////////////////////////////////////////////////////////////wAALCAABAAEBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAAA//EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AKp//2Q==',
    'base64',
  );

/** Writes `bytes` of random-looking data to `path` in 8 MB steps (never holds it all in memory). */
export async function bigFile(path: string, bytes: number): Promise<string> {
  const block = randomBytes(8 * 1024 * 1024);
  const out = createWriteStream(path);
  const hash = createHash('sha256');
  for (let left = bytes; left > 0; left -= block.length) {
    const piece = left >= block.length ? block : block.subarray(0, left);
    hash.update(piece);
    if (!out.write(piece)) await new Promise((r) => out.once('drain', r));
  }
  await new Promise((r) => out.end(r));
  return hash.digest('hex');
}

export interface Fixture {
  /** Display name as picked. */
  name: string;
  path: string;
  size: number;
}

/** Awkward filenames: spaces, %28, +, brackets, unicode and an emoji character (a test input only). */
export const AWKWARD_NAMES = [
  'Lab_04 (Student version).pdf',
  'report%28final%29.pdf',
  'a+b c.pdf',
  '[draft] notes.pdf',
  'résumé ünïcode 日本語.pdf',
  'party \u{1F389} photo.pdf',
];

export function writeSmall(dir: string, name: string, data: Buffer): Fixture {
  const path = join(dir, name);
  writeFileSync(path, data);
  return { name, path, size: data.length };
}
