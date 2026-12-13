import { describe, expect, it } from 'vitest';
import { fitWithin, PRESETS, savedText, smallerName, worthSending } from './plan.ts';

describe('smaller copies: plan', () => {
  it('fits the longest side and keeps the shape', () => {
    expect(fitWithin(4000, 3000, 1600)).toEqual({ width: 1600, height: 1200 });
    expect(fitWithin(3000, 4000, 800)).toEqual({ width: 600, height: 800 });
  });
  it('never makes a picture larger and never under 1 px', () => {
    expect(fitWithin(500, 300, 1600)).toEqual({ width: 500, height: 300 });
    expect(fitWithin(10000, 1, 100)).toEqual({ width: 100, height: 1 });
    expect(fitWithin(0, 0, 100)).toEqual({ width: 0, height: 0 });
  });
  it('names the copy and changes the ending', () => {
    expect(smallerName('beach.png', '.jpg')).toBe('beach (smaller).jpg');
    expect(smallerName('a.b.c.jpeg', '.jpg')).toBe('a.b.c (smaller).jpg');
    expect(smallerName('noext', '.webm')).toBe('noext (smaller).webm');
    expect(smallerName('.hidden', '.jpg')).toBe('.hidden (smaller).jpg');
  });
  it('offers the copy only when it is smaller, and says by how much', () => {
    expect(worthSending(1000, 400)).toBe(true);
    expect(worthSending(1000, 1000)).toBe(false);
    expect(worthSending(1000, 0)).toBe(false);
    expect(savedText(1000, 380)).toBe('62% smaller');
    expect(savedText(1000, 1200)).toBeUndefined();
  });
  it('has presets from larger to smaller', () => {
    expect(PRESETS[0]!.maxSide).toBeGreaterThan(PRESETS[1]!.maxSide);
    expect(PRESETS[0]!.videoBps).toBeGreaterThan(PRESETS[1]!.videoBps);
  });
});
