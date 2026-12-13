import { readExif } from './exifRead.ts';

/** A copy of a picture with its hidden details taken out. The picture itself is not touched. */
export interface PrivateCopy {
  bytes: Uint8Array;
  kind: 'jpeg' | 'png';
  /** What was taken out, in plain words (empty when the picture had nothing hidden). */
  removed: string[];
  /** True when a GPS position was among them. */
  gps: boolean;
}

const XMP_LABEL = 'Notes from editing programs (XMP)';
const TEXT_LABEL = 'Text notes';
const IPTC_LABEL = 'Caption and author fields (IPTC)';
const COMMENT_LABEL = 'Comments';
const TIME_LABEL = 'Time last changed';

const ascii = (b: Uint8Array, at: number, n: number) => String.fromCharCode(...b.subarray(at, at + n));
const same = (b: Uint8Array, at: number, s: string) => ascii(b, at, s.length) === s;

/** The Exif block that only keeps which way up the picture is (a rotated phone photo must stay upright). */
function orientationOnly(o: number): Uint8Array {
  // Marker, length 34, "Exif\0\0", big-endian TIFF with one entry: Orientation (tag 274), short, 1 value.
  return Uint8Array.from([
    0xff, 0xe1, 0x00, 0x22, 0x45, 0x78, 0x69, 0x66, 0x00, 0x00, 0x4d, 0x4d, 0x00, 0x2a, 0x00, 0x00, 0x00, 0x08,
    0x00, 0x01, 0x01, 0x12, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01, 0x00, o, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
  ]);
}

function stripJpeg(b: Uint8Array): PrivateCopy | undefined {
  if (b.length < 4 || b[0] !== 0xff || b[1] !== 0xd8) return undefined;
  const parts: Uint8Array[] = [b.subarray(0, 2)];
  const removed = new Set<string>();
  let gps = false;
  let orientation = 1;
  let pos = 2;
  let sawScan = false;
  while (pos + 4 <= b.length) {
    if (b[pos] !== 0xff) return undefined;
    const m = b[pos + 1];
    if (m === 0xff) {
      pos++; // fill byte
      continue;
    }
    if (m === 0xd8 || m === 0x01 || (m >= 0xd0 && m <= 0xd7)) {
      parts.push(b.subarray(pos, pos + 2));
      pos += 2;
      continue;
    }
    if (m === 0xd9) break;
    const end = pos + 2 + ((b[pos + 2] << 8) | b[pos + 3]);
    if (end > b.length || end < pos + 4) return undefined;
    if (m === 0xda) {
      parts.push(b.subarray(pos)); // the picture's own data, byte for byte
      sawScan = true;
      break;
    }
    const body = pos + 4;
    const icc = m === 0xe2 && same(b, body, 'ICC_PROFILE');
    const drop = m === 0xfe || (m >= 0xe1 && m <= 0xed && !icc) || m === 0xef;
    if (!drop) {
      parts.push(b.subarray(pos, end));
    } else if (m === 0xe1 && same(b, body, 'Exif\0\0')) {
      const facts = readExif(b, body + 6);
      facts.labels.forEach((l) => removed.add(l));
      gps ||= facts.gps;
      if (facts.orientation > orientation) orientation = facts.orientation;
    } else if (m === 0xe1) removed.add(same(b, body, 'http://ns.adobe.com/xap') ? XMP_LABEL : TEXT_LABEL);
    else if (m === 0xed) removed.add(IPTC_LABEL);
    else if (m === 0xfe) removed.add(COMMENT_LABEL);
    else removed.add(TEXT_LABEL);
    pos = end;
  }
  if (!sawScan) return undefined;
  if (orientation > 1) parts.splice(1, 0, orientationOnly(orientation));
  return { bytes: join(parts), kind: 'jpeg', removed: [...removed], gps };
}

const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

function stripPng(b: Uint8Array): PrivateCopy | undefined {
  if (b.length < 20 || PNG_SIGNATURE.some((x, i) => b[i] !== x)) return undefined;
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const parts: Uint8Array[] = [b.subarray(0, 8)];
  const removed = new Set<string>();
  let gps = false;
  let pos = 8;
  let ended = false;
  while (pos + 12 <= b.length) {
    const len = v.getUint32(pos);
    const end = pos + 12 + len;
    if (end > b.length) return undefined;
    const type = ascii(b, pos + 4, 4);
    if (type === 'eXIf') {
      const facts = readExif(b, pos + 8);
      facts.labels.forEach((l) => removed.add(l));
      gps ||= facts.gps;
    } else if (type === 'tEXt' || type === 'zTXt') removed.add(TEXT_LABEL);
    else if (type === 'iTXt') removed.add(same(b, pos + 8, 'XML:com.adobe.xmp') ? XMP_LABEL : TEXT_LABEL);
    else if (type === 'tIME') removed.add(TIME_LABEL);
    else parts.push(b.subarray(pos, end));
    pos = end;
    if (type === 'IEND') {
      ended = true;
      break;
    }
  }
  if (!ended) return undefined;
  return { bytes: join(parts), kind: 'png', removed: [...removed], gps };
}

function join(parts: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

/**
 * A private copy of a JPEG or PNG: Exif (camera, date, GPS), XMP, IPTC, comments and text notes are
 * taken out, colour profiles and the picture data stay as they were. A JPEG keeps only which way up it is.
 * Returns undefined for other kinds of file (HEIC, WebP, …) or damaged ones.
 */
export function privateCopy(bytes: Uint8Array): PrivateCopy | undefined {
  return stripJpeg(bytes) ?? stripPng(bytes);
}
