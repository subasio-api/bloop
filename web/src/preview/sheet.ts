import { fitInCell, planSheet, shortName } from './layout.ts';

type Picture = { source: CanvasImageSource; width: number; height: number; close(): void };

/** A frame from about a tenth of the way into a video (a still, so a video can be previewed too). */
async function videoFrame(file: Blob): Promise<Picture | undefined> {
  const url = URL.createObjectURL(file);
  const video = document.createElement('video');
  video.muted = true;
  video.preload = 'auto';
  video.src = url;
  try {
    await new Promise<void>((ok, bad) => {
      video.onloadeddata = () => ok();
      video.onerror = () => bad(new Error('cannot play'));
    });
    if (video.duration > 0 && Number.isFinite(video.duration)) {
      await new Promise<void>((ok) => {
        video.onseeked = () => ok();
        video.currentTime = video.duration / 10;
      });
    }
    const bitmap = await createImageBitmap(video);
    return { source: bitmap, width: bitmap.width, height: bitmap.height, close: () => bitmap.close() };
  } catch {
    return undefined;
  } finally {
    video.removeAttribute('src');
    URL.revokeObjectURL(url);
  }
}

/** The picture to show for a file, or undefined when this browser can't read it (a document, say). */
async function pictureOf(file: File): Promise<Picture | undefined> {
  if (file.type.startsWith('video/')) return videoFrame(file);
  try {
    const bitmap = await createImageBitmap(file, { imageOrientation: 'from-image' });
    return { source: bitmap, width: bitmap.width, height: bitmap.height, close: () => bitmap.close() };
  } catch {
    return undefined;
  }
}

/**
 * One JPEG with a small thumbnail and the name of each file. Files this browser can't draw get a plain
 * tile with their ending. New pixels only, so nothing of the originals (Exif, GPS) is in it.
 */
export async function contactSheet(files: File[]): Promise<Blob | undefined> {
  const plan = planSheet(files.length);
  if (!plan.cells.length) return undefined;
  const canvas = document.createElement('canvas');
  canvas.width = plan.width;
  canvas.height = plan.height;
  const ctx = canvas.getContext('2d');
  if (!ctx) return undefined;
  ctx.fillStyle = '#fff';
  ctx.fillRect(0, 0, plan.width, plan.height);
  ctx.imageSmoothingQuality = 'high';
  for (const [i, file] of files.entries()) {
    const cell = plan.cells[i]!;
    ctx.fillStyle = '#eee';
    ctx.fillRect(cell.x, cell.y, cell.w, cell.h);
    const pic = await pictureOf(file);
    if (pic) {
      const at = fitInCell(cell, pic.width, pic.height);
      ctx.drawImage(pic.source, at.x, at.y, at.w, at.h);
      pic.close();
    } else {
      ctx.fillStyle = '#555';
      ctx.font = 'bold 32px sans-serif';
      ctx.textAlign = 'center';
      ctx.fillText((file.name.split('.').pop() ?? '').slice(0, 5).toUpperCase(), cell.x + cell.w / 2, cell.y + cell.h / 2);
    }
    ctx.fillStyle = '#222';
    ctx.font = '14px sans-serif';
    ctx.textAlign = 'left';
    ctx.fillText(shortName(file.name), cell.x, cell.y + cell.h + 18);
  }
  return new Promise((done) => canvas.toBlob((b) => done(b ?? undefined), 'image/jpeg', 0.8));
}
