/** What a block of camera data (Exif, a TIFF structure) tells about the photo, in words for a person. */
export interface ExifFacts {
  /** Plain-words names of what the block holds. */
  labels: string[];
  /** True when it holds a GPS position. */
  gps: boolean;
  /** The picture's rotation, 1 to 8 (1 = upright), if it says one. */
  orientation: number;
}

const GPS_LABEL = 'Where it was taken (GPS)';
const MAKE_LABEL = 'Camera make and model';
const DATE_LABEL = 'Date and time taken';
const OTHER_LABEL = 'Other camera details';

/** Reads the TIFF structure at `start` (its byte-order mark). Never throws: bad data gives fewer facts. */
export function readExif(b: Uint8Array, start: number): ExifFacts {
  const facts: ExifFacts = { labels: [], gps: false, orientation: 1 };
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  try {
    const order = b[start] === 0x49 && b[start + 1] === 0x49 ? true : b[start] === 0x4d && b[start + 1] === 0x4d ? false : undefined;
    if (order === undefined) return facts;
    const u16 = (o: number) => v.getUint16(start + o, order);
    const u32 = (o: number) => v.getUint32(start + o, order);
    if (u16(2) !== 42) return facts;
    const tags = (ifd: number): Map<number, number> => {
      const found = new Map<number, number>();
      const n = u16(ifd);
      for (let i = 0; i < Math.min(n, 512); i++) {
        const e = ifd + 2 + i * 12;
        // A value that fits in the entry starts there; the number is only used for the few short ones read below.
        found.set(u16(e), e + 8);
      }
      return found;
    };
    const ifd0 = tags(u32(4));
    const has = (...t: number[]) => t.some((x) => ifd0.has(x));
    const gpsAt = ifd0.get(0x8825);
    if (gpsAt !== undefined) {
      const ptr = u32(gpsAt);
      if (u16(ptr) > 0) {
        facts.gps = true;
        facts.labels.push(GPS_LABEL);
      }
    }
    if (has(0x010f, 0x0110)) facts.labels.push(MAKE_LABEL);
    let dated = has(0x0132);
    const exifAt = ifd0.get(0x8769);
    let deeper = false;
    if (exifAt !== undefined) {
      const sub = tags(u32(exifAt));
      dated = dated || sub.has(0x9003) || sub.has(0x9004);
      deeper = sub.size > 0;
    }
    if (dated) facts.labels.push(DATE_LABEL);
    if (deeper || has(0x0131, 0x013b, 0x8298, 0x010e)) facts.labels.push(OTHER_LABEL);
    const o = ifd0.get(0x0112);
    if (o !== undefined) {
      const val = u16(o);
      if (val >= 1 && val <= 8) facts.orientation = val;
    }
  } catch {
    // A damaged block still gets removed; the report just says less.
  }
  if (!facts.labels.length) facts.labels.push(OTHER_LABEL);
  return facts;
}
