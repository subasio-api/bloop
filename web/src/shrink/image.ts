import { fitWithin, type Preset } from './plan.ts';

/**
 * A smaller JPEG of a picture, made in a canvas on this device. The copy is new pixels, so it carries none of
 * the original's Exif. Transparent areas turn white, as JPEG has no transparency. Returns undefined when the
 * browser cannot read the picture or write a JPEG.
 */
export async function shrinkImage(
  file: Blob,
  preset: Preset,
): Promise<{ blob: Blob; width: number; height: number } | undefined> {
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file, { imageOrientation: 'from-image' });
  } catch {
    return undefined;
  }
  try {
    const { width, height } = fitWithin(bitmap.width, bitmap.height, preset.maxSide);
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext('2d');
    if (!ctx) return undefined;
    ctx.fillStyle = '#fff';
    ctx.fillRect(0, 0, width, height);
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(bitmap, 0, 0, width, height);
    const blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, 'image/jpeg', preset.quality));
    return blob && blob.type === 'image/jpeg' ? { blob, width, height } : undefined;
  } finally {
    bitmap.close();
  }
}
