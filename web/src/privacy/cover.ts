/** A box on a picture, in the picture's own pixels. */
export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Raw pixels, four bytes each (red, green, blue, alpha), row by row. */
export interface Pixels {
  data: Uint8ClampedArray;
  width: number;
  height: number;
}

/** The box as whole pixels inside the picture, or undefined if nothing of it is inside. */
export function fitBox(b: Box, width: number, height: number): Box | undefined {
  const x0 = Math.max(0, Math.floor(Math.min(b.x, b.x + b.w)));
  const y0 = Math.max(0, Math.floor(Math.min(b.y, b.y + b.h)));
  const x1 = Math.min(width, Math.ceil(Math.max(b.x, b.x + b.w)));
  const y1 = Math.min(height, Math.ceil(Math.max(b.y, b.y + b.h)));
  if (!(x1 > x0 && y1 > y0)) return undefined;
  return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

/**
 * Paints each box with one solid, fully opaque colour (not a blur, which can be undone), changing the
 * pixels in place. Whatever was under the boxes is gone; pixels outside them are not touched.
 */
export function coverBoxes(px: Pixels, boxes: Box[], rgb: [number, number, number] = [0, 0, 0]): void {
  for (const raw of boxes) {
    const b = fitBox(raw, px.width, px.height);
    if (!b) continue;
    for (let y = b.y; y < b.y + b.h; y++) {
      let i = (y * px.width + b.x) * 4;
      for (let x = 0; x < b.w; x++, i += 4) {
        px.data[i] = rgb[0];
        px.data[i + 1] = rgb[1];
        px.data[i + 2] = rgb[2];
        px.data[i + 3] = 255;
      }
    }
  }
}

/** A new picture holding only the box; the rest is not carried over. Undefined if the box is outside. */
export function cropPixels(px: Pixels, box: Box): Pixels | undefined {
  const b = fitBox(box, px.width, px.height);
  if (!b) return undefined;
  const data = new Uint8ClampedArray(b.w * b.h * 4);
  for (let y = 0; y < b.h; y++) {
    const from = ((b.y + y) * px.width + b.x) * 4;
    data.set(px.data.subarray(from, from + b.w * 4), y * b.w * 4);
  }
  return { data, width: b.w, height: b.h };
}
