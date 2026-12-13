import { describe, expect, it } from 'vitest';
import { privateCopy } from './stripMeta.ts';

const enc = (s: string) => [...new TextEncoder().encode(s)];
const u16 = (n: number) => [n >> 8, n & 255];
const seg = (marker: number, body: number[]) => [0xff, marker, ...u16(body.length + 2), ...body];

/** A big-endian Exif block: Make, Orientation, a GPS pointer to one entry, and Date taken in the Exif IFD. */
function exif(orientation: number, withGps: boolean): number[] {
  const u32 = (n: number) => [...u16(n >> 16), ...u16(n & 0xffff)];
  const count = withGps ? 4 : 3;
  const gpsAt = 8 + 2 + count * 12 + 4;
  const subAt = gpsAt + (withGps ? 2 + 12 + 4 : 0);
  const entries: number[][] = [
    [...u16(0x010f), ...u16(2), ...u32(4), ...enc('Cam\0')],
    [...u16(0x0112), ...u16(3), ...u32(1), ...u16(orientation), 0, 0],
    ...(withGps ? [[...u16(0x8825), ...u16(4), ...u32(1), ...u32(gpsAt)]] : []),
    [...u16(0x8769), ...u16(4), ...u32(1), ...u32(subAt)],
  ];
  const ifd0 = [...u16(entries.length), ...entries.flat(), ...u32(0)];
  const gpsIfd = withGps ? [...u16(1), ...u16(2), ...u16(2), ...u32(2), ...enc('N\0'), 0, 0, ...u32(0)] : [];
  const sub = [...u16(1), ...u16(0x9003), ...u16(2), ...u32(4), ...enc('x:y\0'), ...u32(0)];
  return [...enc('MM'), ...u16(42), ...u32(8), ...ifd0, ...gpsIfd, ...sub];
}
const exifSeg = (o: number, gps: boolean) => seg(0xe1, [...enc('Exif\0\0'), ...exif(o, gps)]);

const SCAN = [0xff, 0xda, 0x00, 0x08, 1, 1, 0, 0, 63, 0, 0x12, 0x34, 0xff, 0x00, 0x56, 0x78];
function jpeg(...middle: number[][]): Uint8Array {
  return Uint8Array.from([
    0xff,
    0xd8,
    ...seg(0xe0, [...enc('JFIF\0'), 1, 1, 0, 0, 1, 0, 1, 0, 0]),
    ...middle.flat(),
    ...seg(0xdb, [0, ...new Array(64).fill(8)]),
    ...SCAN,
    0xff,
    0xd9,
  ]);
}
const has = (b: Uint8Array, s: string) => new TextDecoder('latin1').decode(b).includes(s);
const scanOf = (b: Uint8Array) => b.subarray(b.length - SCAN.length - 2);

describe('private copy of a JPEG', () => {
  it('removes GPS, camera, date, XMP, IPTC and comments and says what', () => {
    const src = jpeg(
      exifSeg(1, true),
      seg(0xe1, [...enc('http://ns.adobe.com/xap/1.0/\0'), ...enc('<x:xmpmeta>secret</x:xmpmeta>')]),
      seg(0xed, [...enc('Photoshop 3.0\0'), ...enc('Jane Doe')]),
      seg(0xfe, enc('taken at home')),
    );
    const out = privateCopy(src)!;
    expect(out.kind).toBe('jpeg');
    expect(out.gps).toBe(true);
    expect(out.removed).toEqual(
      expect.arrayContaining([
        'Where it was taken (GPS)',
        'Camera make and model',
        'Date and time taken',
        'Notes from editing programs (XMP)',
        'Caption and author fields (IPTC)',
        'Comments',
      ]),
    );
    for (const s of ['Exif', 'Cam', 'secret', 'Jane Doe', 'taken at home', 'xmpmeta']) expect(has(out.bytes, s)).toBe(false);
    expect(out.bytes.length).toBeLessThan(src.length);
  });
  it('keeps the picture data byte for byte, the JFIF header and the tables', () => {
    const src = jpeg(exifSeg(1, true));
    const out = privateCopy(src)!;
    expect([...scanOf(out.bytes)]).toEqual([...scanOf(src)]);
    expect(has(out.bytes, 'JFIF')).toBe(true);
    expect([...out.bytes.subarray(0, 2)]).toEqual([0xff, 0xd8]);
  });
  it('keeps a colour profile', () => {
    const icc = seg(0xe2, [...enc('ICC_PROFILE\0'), 1, 1, 9, 9, 9]);
    const out = privateCopy(jpeg(icc, seg(0xe2, [...enc('MPF\0'), 1, 2, 3])))!;
    expect(has(out.bytes, 'ICC_PROFILE')).toBe(true);
    expect(has(out.bytes, 'MPF')).toBe(false);
  });
  it('keeps only which way up a rotated photo is', () => {
    const out = privateCopy(jpeg(exifSeg(6, true)))!;
    expect(out.gps).toBe(true);
    const again = privateCopy(out.bytes)!;
    // The copy's only Exif is the rotation: no GPS, no camera, no date.
    expect(again.gps).toBe(false);
    expect(again.removed).toEqual(['Other camera details']);
    expect(has(out.bytes, 'Cam')).toBe(false);
    const at = new TextDecoder('latin1').decode(out.bytes).indexOf('Exif');
    expect(out.bytes[at + 6 + 8 + 2 + 8 + 1]).toBe(6);
  });
  it('a photo without hidden details comes back the same', () => {
    const src = jpeg();
    const out = privateCopy(src)!;
    expect(out.removed).toEqual([]);
    expect(out.gps).toBe(false);
    expect([...out.bytes]).toEqual([...src]);
  });
  it('refuses what is not a JPEG or PNG, or is cut short', () => {
    expect(privateCopy(Uint8Array.from(enc('GIF89a....')))).toBeUndefined();
    expect(privateCopy(Uint8Array.from(enc('....ftypheic....')))).toBeUndefined();
    expect(privateCopy(jpeg().subarray(0, 20))).toBeUndefined();
    expect(privateCopy(new Uint8Array())).toBeUndefined();
  });
});

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc = (b: number[]) => {
  let c = 0xffffffff;
  for (const x of b) c = crcTable[(c ^ x) & 255] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};
const chunk = (type: string, data: number[]) => {
  const body = [...enc(type), ...data];
  const c = crc(body);
  return [0, 0, 0, data.length, ...body, c >>> 24, (c >>> 16) & 255, (c >>> 8) & 255, c & 255].map((x, i) =>
    i === 0 ? (data.length >>> 24) & 255 : i === 1 ? (data.length >>> 16) & 255 : i === 2 ? (data.length >>> 8) & 255 : x,
  );
};
const png = (...extra: number[][]) =>
  Uint8Array.from([
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
    ...chunk('IHDR', [0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]),
    ...extra.flat(),
    ...chunk('IDAT', [1, 2, 3, 4, 5]),
    ...chunk('IEND', []),
  ]);

describe('private copy of a PNG', () => {
  it('removes Exif, text, XMP and the time stamp; keeps the rest chunk for chunk', () => {
    const keep = chunk('gAMA', [0, 1, 0x86, 0xa0]);
    const src = png(
      keep,
      chunk('eXIf', exif(1, true)),
      chunk('tEXt', [...enc('Author\0Jane Doe')]),
      chunk('iTXt', [...enc('XML:com.adobe.xmp\0'), 0, 0, 0, 0, ...enc('<x/>')]),
      chunk('tIME', [7, 232, 12, 12, 1, 2, 3]),
    );
    const out = privateCopy(src)!;
    expect(out.kind).toBe('png');
    expect(out.gps).toBe(true);
    expect(out.removed).toEqual(
      expect.arrayContaining(['Where it was taken (GPS)', 'Text notes', 'Notes from editing programs (XMP)', 'Time last changed']),
    );
    expect([...out.bytes]).toEqual([...png(keep)]);
  });
  it('refuses a PNG without its end', () => {
    expect(privateCopy(png().subarray(0, 40))).toBeUndefined();
  });
});
