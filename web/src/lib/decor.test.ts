import { describe, expect, it } from 'vitest';
import {
  MAX_STICKERS,
  STICKERS,
  WALLPAPERS,
  addSticker,
  cleanDecor,
  DEFAULT_DECOR,
  isDefault,
  removeSticker,
  updateSticker,
} from './decor.ts';

describe('decor', () => {
  it('has 8 wallpapers (plus plain) and 16 stickers', () => {
    expect(WALLPAPERS.length - 1).toBe(8);
    expect(STICKERS.length).toBe(16);
  });

  it('falls back to the default for garbage', () => {
    for (const bad of [null, undefined, 5, 'x', [], { wall: 'evil', ring: 'red' }])
      expect(isDefault(cleanDecor(bad))).toBe(true);
  });

  it('keeps good values, clamps numbers, drops unknown stickers and duplicates', () => {
    const d = cleanDecor({
      wall: 'ocean',
      ring: 'pink',
      stickers: [
        { id: 'a', k: 'plant', x: 2, y: -1, s: 9, r: 999 },
        { id: 'a', k: 'lamp', x: 0.5, y: 0.5, s: 0.1, r: 0 },
        { id: 'b', k: 'virus', x: 0.5, y: 0.5 },
        { id: 'c', k: 'trophy', x: 'no', y: NaN, s: 'big', r: 'spin' },
        { k: 'rug' },
      ],
    });
    expect(d.wall).toBe('ocean');
    expect(d.ring).toBe('pink');
    expect(d.stickers.map((s) => s.id)).toEqual(['a', 'c']);
    expect(d.stickers[0]).toMatchObject({ x: 1, y: 0, s: 0.4, r: 360 });
    expect(d.stickers[1]).toMatchObject({ x: 0.5, y: 0.5, r: 0 });
  });

  it('never accepts more than the sticker limit', () => {
    const many = Array.from({ length: 200 }, (_, i) => ({ id: `s${i}`, k: 'plant' }));
    expect(cleanDecor({ stickers: many }).stickers).toHaveLength(MAX_STICKERS);
  });

  it('adds, resizes, rotates and removes stickers', () => {
    let d = addSticker(DEFAULT_DECOR, 'cactus', 'one');
    d = addSticker(d, 'pizza', 'two');
    expect(d.stickers).toHaveLength(2);
    expect(d.stickers[0].x).not.toBe(d.stickers[1].x);
    d = updateSticker(d, 'one', { s: 5, r: 30 });
    expect(d.stickers[0]).toMatchObject({ s: 0.4, r: 30 });
    d = removeSticker(d, 'one');
    expect(d.stickers.map((s) => s.id)).toEqual(['two']);
  });
});
