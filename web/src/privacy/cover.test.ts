import { describe, expect, it } from 'vitest';
import { coverBoxes, cropPixels, fitBox, type Pixels } from './cover.ts';

/** A picture whose every pixel is different, so any change shows. */
function picture(width: number, height: number): Pixels {
  const data = new Uint8ClampedArray(width * height * 4);
  for (let i = 0; i < width * height; i++) {
    data[i * 4] = (i * 7) % 251;
    data[i * 4 + 1] = (i * 13) % 241;
    data[i * 4 + 2] = (i * 29) % 239;
    data[i * 4 + 3] = 200; // not opaque, to see the cover make it so
  }
  return { data, width, height };
}
const at = (p: Pixels, x: number, y: number) => [...p.data.subarray((y * p.width + x) * 4, (y * p.width + x) * 4 + 4)];

describe('cover', () => {
  it('makes the box one solid opaque colour and leaves every other pixel as it was', () => {
    const p = picture(20, 10);
    const before = picture(20, 10);
    coverBoxes(p, [{ x: 5, y: 2, w: 6, h: 4 }]);
    let changed = 0;
    for (let y = 0; y < 10; y++)
      for (let x = 0; x < 20; x++) {
        const inside = x >= 5 && x < 11 && y >= 2 && y < 6;
        if (inside) {
          expect(at(p, x, y)).toEqual([0, 0, 0, 255]);
          changed++;
        } else expect(at(p, x, y)).toEqual(at(before, x, y));
      }
    expect(changed).toBe(24);
  });
  it('leaves nothing of what was underneath', () => {
    const p = picture(8, 8);
    coverBoxes(p, [{ x: 0, y: 0, w: 8, h: 8 }], [10, 20, 30]);
    expect(new Set(Array.from({ length: 64 }, (_, i) => at(p, i % 8, Math.floor(i / 8)).join())).size).toBe(1);
  });
  it('clamps boxes to the picture, takes reversed ones and ignores outside ones', () => {
    expect(fitBox({ x: -5, y: -5, w: 10, h: 10 }, 20, 10)).toEqual({ x: 0, y: 0, w: 5, h: 5 });
    expect(fitBox({ x: 10, y: 8, w: -4, h: -3 }, 20, 10)).toEqual({ x: 6, y: 5, w: 4, h: 3 });
    expect(fitBox({ x: 30, y: 0, w: 5, h: 5 }, 20, 10)).toBeUndefined();
    expect(fitBox({ x: 1, y: 1, w: 0, h: 5 }, 20, 10)).toBeUndefined();
    const p = picture(4, 4);
    const before = [...p.data];
    coverBoxes(p, [{ x: 9, y: 9, w: 3, h: 3 }]);
    expect([...p.data]).toEqual(before);
  });
  it('covers several boxes', () => {
    const p = picture(10, 10);
    coverBoxes(p, [
      { x: 0, y: 0, w: 2, h: 2 },
      { x: 8, y: 8, w: 2, h: 2 },
    ]);
    expect(at(p, 1, 1)).toEqual([0, 0, 0, 255]);
    expect(at(p, 9, 9)).toEqual([0, 0, 0, 255]);
    expect(at(p, 5, 5)).toEqual(at(picture(10, 10), 5, 5));
  });
});

describe('crop', () => {
  it('keeps only the box, pixel for pixel', () => {
    const p = picture(20, 10);
    const c = cropPixels(p, { x: 3, y: 2, w: 5, h: 4 })!;
    expect([c.width, c.height, c.data.length]).toEqual([5, 4, 80]);
    for (let y = 0; y < 4; y++) for (let x = 0; x < 5; x++) expect(at(c, x, y)).toEqual(at(p, x + 3, y + 2));
  });
  it('refuses a box outside the picture', () => {
    expect(cropPixels(picture(4, 4), { x: 10, y: 10, w: 2, h: 2 })).toBeUndefined();
  });
  it('a cover inside a crop leaves no trace of what was under it', () => {
    const p = picture(10, 10);
    coverBoxes(p, [{ x: 4, y: 4, w: 2, h: 2 }]);
    const c = cropPixels(p, { x: 2, y: 2, w: 6, h: 6 })!;
    expect(at(c, 2, 2)).toEqual([0, 0, 0, 255]);
  });
});
