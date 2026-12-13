import { describe, expect, it } from 'vitest';
import { blake3 } from 'hash-wasm';
import { Incoming, chunks, chunkSize, displayName, safeFileName, type FileOffer, type Sink } from './transfer.ts';

class MemSink implements Sink {
  files = new Map<string, Uint8Array>();
  async size(n: string) {
    return this.files.get(n)?.length ?? 0;
  }
  async write(n: string, off: number, bytes: Uint8Array) {
    const old = this.files.get(n) ?? new Uint8Array();
    const next = new Uint8Array(Math.max(old.length, off + bytes.length));
    next.set(old);
    next.set(bytes, off);
    this.files.set(n, next);
  }
  async hash(n: string) {
    return blake3(this.files.get(n)!);
  }
  async remove(n: string) {
    this.files.delete(n);
  }
}

const data = Uint8Array.from({ length: 3 * 1024 * 1024 + 123 }, (_, i) => (i * 7) & 255);
const blob = new Blob([data]);
const offer = async (): Promise<FileOffer> => ({
  t: 'file',
  id: '1',
  name: 'a.bin',
  size: data.length,
  mime: '',
  hash: await blake3(data),
});

describe('transfer', () => {
  it('caps chunk size at 64 KB and respects smaller SCTP limits', () => {
    expect(chunkSize(262144)).toBe(262144);
    expect(chunkSize(1024 ** 3)).toBe(262144);
    expect(chunkSize(16384)).toBe(16384);
    expect(chunkSize(undefined)).toBe(16384);
  });
  it('reassembles and verifies a file', async () => {
    const sink = new MemSink();
    const inc = new Incoming(await offer(), sink, 's');
    expect(await inc.start()).toBe(0);
    let r = '';
    for await (const c of chunks(blob, 0, 65536)) r = await inc.push(c);
    expect(r).toBe('done');
    expect(sink.files.get('s')).toEqual(data);
  });
  it('resumes from where it stopped', async () => {
    const sink = new MemSink();
    const o = await offer();
    const first = new Incoming(o, sink, 's');
    await first.start();
    let n = 0;
    for await (const c of chunks(blob, 0, 65536)) {
      await first.push(c);
      if (++n === 20) break;
    }
    const second = new Incoming(o, sink, 's');
    const from = await second.start();
    expect(from).toBe(20 * 65536);
    let r = '';
    for await (const c of chunks(blob, from, 65536)) r = await second.push(c);
    expect(r).toBe('done');
    expect(sink.files.get('s')).toEqual(data);
  });
  it('rejects damaged data and discards it', async () => {
    const sink = new MemSink();
    const inc = new Incoming({ ...(await offer()), hash: 'nope' }, sink, 's');
    await inc.start();
    let r = '';
    for await (const c of chunks(blob, 0, 65536)) r = await inc.push(c);
    expect(r).toBe('bad');
    expect(sink.files.has('s')).toBe(false);
  });
  it('counts what an opening sink says a piece held: packed pieces, and none for a repeat', async () => {
    // Stands in for the storage worker: a piece is [flag][bytes], `0` says "had it already".
    const sink = new MemSink();
    const opening: Sink = {
      ...sink,
      size: (n) => sink.size(n),
      hash: (n) => sink.hash(n),
      remove: (n) => sink.remove(n),
      write: async (n, off, piece, most) => {
        if (piece[0] === 0) return 0;
        const bytes = piece.subarray(1).length ? new Uint8Array(piece[1] * 1000).fill(piece[2]) : piece.subarray(1);
        if (bytes.length > (most ?? Infinity)) throw new Error('too long');
        await sink.write(n, off, bytes);
        return bytes.length;
      },
    };
    const whole = new Uint8Array(5000).fill(4);
    const o = { ...(await offer()), size: 5000, hash: await blake3(whole), z: 1 as const };
    const inc = new Incoming(o, opening, 's', 0);
    await inc.start();
    expect(await inc.push(Uint8Array.of(1, 3, 4))).toBe('more'); // 3 bytes in, 3000 out
    expect(await inc.push(Uint8Array.of(0, 3, 4))).toBe('more'); // a repeat
    expect(inc.received).toBe(3000);
    expect(await inc.push(Uint8Array.of(1, 2, 4))).toBe('done');
    expect(sink.files.get('s')).toEqual(whole);
    // A piece that would run past the end fails the file.
    const again = new Incoming(o, opening, 't', 0);
    await again.start();
    await again.push(Uint8Array.of(1, 4, 4));
    await expect(again.push(Uint8Array.of(1, 2, 4))).rejects.toThrow('too long');
  });
});

describe('safari-style files and names', () => {
  it('streams exact-size chunks from an arbitrary offset, last one short', async () => {
    const data = new Uint8Array(200_000).map((_, i) => i % 251);
    const out: number[] = [];
    for await (const c of chunks(new Blob([data]), 70_000, 65536)) out.push(c.length);
    expect(out).toEqual([65536, 64464]);
  });
  it('reads in order even when the stream delivers odd-sized pieces', async () => {
    const data = new Uint8Array(100_000).map((_, i) => i % 199);
    const odd = {
      size: data.length,
      slice: () => odd,
      stream: () =>
        new ReadableStream<Uint8Array>({
          start(c) {
            for (let i = 0; i < data.length; i += 7777) c.enqueue(data.slice(i, i + 7777));
            c.close();
          },
        }),
    } as unknown as Blob;
    const got: number[] = [];
    for await (const c of chunks(odd, 0, 16384)) got.push(...c);
    expect(Uint8Array.from(got)).toEqual(data);
  });
  it('cleans names for saving and decodes them for display', () => {
    expect(displayName('Lab_04%20%28Student%20version%29.pdf')).toBe('Lab_04 (Student version).pdf');
    expect(displayName('100%.pdf')).toBe('100%.pdf');
    expect(displayName('bad%E0%A4%A.pdf')).toBe('bad%E0%A4%A.pdf');
    expect(safeFileName('a/b:c*d?.txt')).toBe('a_b_c_d_.txt');
    expect(safeFileName('CON.txt')).toBe('_CON.txt');
    expect(safeFileName('  ')).toBe('file');
    expect(safeFileName('Lab_04 (Student version).pdf')).toBe('Lab_04 (Student version).pdf');
  });
  it('a name from another device can name no folder and hide no order', () => {
    // Given to the desktop save dialog as its default path: a path would open it in that folder.
    const startup = 'C:\\Users\\me\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\run.bat';
    for (const name of [startup, '..\\..\\run.bat', '../../run.bat', '/etc/cron.d/x']) {
      expect(safeFileName(name)).not.toMatch(/[\\/:]/);
      expect(safeFileName(name)).not.toMatch(/^\./);
    }
    // A right-to-left override would show "photo\u202Egpj.exe" as "photoexe.jpg".
    expect(safeFileName('photo\u202Egpj.exe')).toBe('photogpj.exe');
    expect(displayName('photo\u202Egpj.exe')).toBe('photogpj.exe');
    expect(displayName('photo%E2%80%AEgpj.exe')).toBe('photogpj.exe');
    expect(displayName('\u2067report\u2069.pdf')).toBe('report.pdf');
  });
});
