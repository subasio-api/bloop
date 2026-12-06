import { describe, expect, it } from 'vitest';
import { COLOURS, FRUITS, tokenFor } from './fruit.ts';
import { safetyCode } from './crypto.ts';
import { DRAW } from '../ui/Fruit.tsx';

describe('fruit safety tokens', () => {
  it('maps every byte to a distinct fruit and colour', () => {
    const seen = new Set<string>();
    for (let b = 0; b < 256; b++) seen.add(tokenFor(b).label);
    expect(seen.size).toBe(256);
    expect(FRUITS).toHaveLength(32);
    expect(COLOURS).toHaveLength(8);
  });

  it('is deterministic', () => {
    expect(tokenFor(77)).toEqual(tokenFor(77));
    expect(tokenFor(0).label).toBe('Red Apple');
    expect(tokenFor(255).label).toBe('Pink Guava');
  });

  it('labels the first four hash bytes', () => {
    const hash = Uint8Array.from([0, 1, 33, 255, 9, 9]);
    expect(safetyCode(hash).map((t) => t.label)).toEqual(['Red Apple', 'Red Pear', 'Orange Pear', 'Pink Guava']);
  });

  it('has a drawing for every fruit', () => {
    for (const f of FRUITS) expect(typeof DRAW[f]).toBe('function');
  });
});
