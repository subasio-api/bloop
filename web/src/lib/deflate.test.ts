import { randomBytes } from 'node:crypto';
import { describe, expect, it } from 'vitest';
import { MAX_UNPACKED, deflate, inflate, packer, unpack, worthDeflating } from './deflate.ts';

const text = (n: number) => new TextEncoder().encode('meet me by the fountain at noon\n'.repeat(n));

describe('packed chunks', () => {
  it('tries text and unknown data, not formats that are compressed already', () => {
    expect(worthDeflating('text/plain', 'notes.txt')).toBe(true);
    expect(worthDeflating('', 'data.bin')).toBe(true);
    expect(worthDeflating('application/json', 'a.json')).toBe(true);
    expect(worthDeflating('audio/wav', 'a.wav')).toBe(true);
    for (const [mime, name] of [
      ['image/jpeg', 'a.jpg'],
      ['video/mp4', 'a.mp4'],
      ['application/zip', 'a.zip'],
      ['application/pdf', 'a.pdf'],
      ['', 'photo.HEIC'],
      ['application/octet-stream', 'backup.7z'],
      ['application/vnd.openxmlformats-officedocument.wordprocessingml.document', 'a.docx'],
    ])
      expect(worthDeflating(mime, name), name).toBe(false);
  });

  it('packs a chunk that shrinks, and unpacks it to the same bytes', async () => {
    const chunk = text(4000);
    const packed = await packer()(chunk);
    expect(packed[0]).toBe(1);
    expect(packed.length).toBeLessThan(chunk.length / 10);
    expect(await unpack(packed, chunk.length)).toEqual(chunk);
  });

  it('sends a chunk as it is when it does not shrink, and stops trying for that file', async () => {
    const pack = packer();
    const noise = new Uint8Array(randomBytes(64 * 1024));
    const first = await pack(noise);
    expect(first[0]).toBe(0);
    expect(first.length).toBe(noise.length + 1);
    expect(await unpack(first, noise.length)).toEqual(noise);
    // Text later in the same file is not tried any more.
    expect((await pack(text(100)))[0]).toBe(0);
    // An empty chunk.
    expect(await unpack(await packer()(new Uint8Array(0)), 0)).toEqual(new Uint8Array(0));
  });

  it('refuses a chunk that unpacks to more than is left of the file, or more than a chunk', async () => {
    const chunk = text(1000);
    const packed = await packer()(chunk);
    await expect(unpack(packed, chunk.length - 1)).rejects.toThrow();
    const bomb = await deflate(new Uint8Array(MAX_UNPACKED + 1));
    await expect(inflate(bomb, MAX_UNPACKED)).rejects.toThrow();
    const big = await packer()(new Uint8Array(MAX_UNPACKED + 1));
    await expect(unpack(big, Infinity)).rejects.toThrow();
  });

  it('refuses bytes that are not a packed chunk', async () => {
    await expect(unpack(Uint8Array.of(7, 1, 2), 10)).rejects.toThrow();
    await expect(unpack(Uint8Array.of(1, 0xff, 0xff, 0xff), 10)).rejects.toThrow();
    await expect(unpack(Uint8Array.of(0, 1, 2, 3), 2)).rejects.toThrow();
  });
});
