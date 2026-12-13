import { coverBoxes, cropPixels, type Box } from './cover.ts';

/** A copy of the name with a word before its dot: `holiday.jpg` -> `holiday (private).jpg`. */
export function renamed(name: string, word: string, ext?: string): string {
  const dot = name.lastIndexOf('.');
  const stem = dot > 0 ? name.slice(0, dot) : name;
  return `${stem} (${word})${ext ?? (dot > 0 ? name.slice(dot) : '')}`;
}

/**
 * A new PNG made only from the pixels: the covers painted solid, then the crop. A PNG written by the
 * browser from raw pixels carries nothing of the original file (no Exif, no profile, no text).
 */
export async function flattenImage(
  source: ImageBitmap,
  covers: Box[],
  crop: Box | undefined,
): Promise<Blob | undefined> {
  const canvas = document.createElement('canvas');
  canvas.width = source.width;
  canvas.height = source.height;
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) return undefined;
  ctx.drawImage(source, 0, 0);
  const whole = ctx.getImageData(0, 0, canvas.width, canvas.height);
  coverBoxes(whole, covers);
  const px = crop ? cropPixels(whole, crop) : whole;
  if (!px) return undefined;
  const out = document.createElement('canvas');
  out.width = px.width;
  out.height = px.height;
  const octx = out.getContext('2d');
  if (!octx) return undefined;
  octx.putImageData(new ImageData(px.data as Uint8ClampedArray<ArrayBuffer>, px.width, px.height), 0, 0);
  return new Promise((done) => out.toBlob((b) => done(b ?? undefined), 'image/png'));
}
