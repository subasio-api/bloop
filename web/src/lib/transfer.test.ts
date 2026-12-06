import { describe, expect, it } from 'vitest';
import { blake3 } from 'hash-wasm';
import { Incoming, chunks, chunkSize, type FileOffer, type Sink } from './transfer.ts';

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
    expect(chunkSize(262144)).toBe(65536);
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
});
