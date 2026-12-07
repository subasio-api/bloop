import { describe, expect, it } from 'vitest';
import { cleanDecor, isDefault } from './decor.ts';
import {
  FURN_KINDS,
  MAX_ITEMS,
  cleanItems,
  clampItem,
  fits,
  freeSpotFor,
  sizeOf,
  starterItems,
  type Furn,
} from './furniture.ts';
import { DESK_COLS, DESK_ROWS, geometry } from './scene.ts';

const g = geometry(640, 4);
const f = (o: Partial<Furn>): Furn => ({ id: 'a', k: 'plant', c: 2, r: 2, t: 0, ...o });
const desk = (c: number, r: number) => ({ c, r, w: DESK_COLS, h: DESK_ROWS });

describe('furniture', () => {
  it('has 15 kinds including rugs and a game table', () => {
    expect(FURN_KINDS).toHaveLength(15);
    expect(FURN_KINDS).toContain('game-table');
  });

  it('swaps the footprint on a quarter turn but never for wall items', () => {
    expect(sizeOf(f({ k: 'couch', t: 0 }))).toEqual({ w: 3, h: 1 });
    expect(sizeOf(f({ k: 'couch', t: 1 }))).toEqual({ w: 1, h: 3 });
    expect(sizeOf(f({ k: 'whiteboard', t: 1 }))).toEqual({ w: 2, h: 1 });
  });

  it('keeps items in the room and wall items on the wall', () => {
    const c = clampItem(g, f({ k: 'couch', c: 99, r: 99, t: 5 }));
    expect(c.t).toBe(1);
    expect(c.c + sizeOf(c).w).toBeLessThanOrEqual(g.cols);
    expect(c.r + sizeOf(c).h).toBeLessThanOrEqual(g.rows);
    expect(clampItem(g, f({ k: 'poster', r: 6 })).r).toBe(0);
  });

  it('refuses furniture on a desk or another solid item, but allows rugs under anything', () => {
    const desks = [desk(2, 2)];
    expect(fits(g, f({ c: 3, r: 3 }), [], desks)).toBe(false);
    expect(fits(g, f({ c: 0, r: 5 }), [], desks)).toBe(true);
    expect(fits(g, f({ k: 'rug-rect', c: 1, r: 2 }), [], desks)).toBe(true);
    expect(fits(g, f({ id: 'b', c: 0, r: 5 }), [f({ c: 0, r: 5 })], [])).toBe(false);
    expect(fits(g, f({ id: 'a', c: 0, r: 5 }), [f({ c: 0, r: 5 })], [])).toBe(true);
  });

  it('finds the nearest free spot, never on a desk', () => {
    const desks = [desk(2, 2)];
    const s = freeSpotFor(g, f({ c: 3, r: 3 }), [], desks)!;
    expect(fits(g, s, [], desks)).toBe(true);
  });

  it('starter room fits and is the default look', () => {
    for (const w of [390, 640, 1100]) {
      const geo = geometry(w, 3);
      for (const i of starterItems(geo)) {
        expect(i.c + sizeOf(i).w).toBeLessThanOrEqual(geo.cols);
        expect(i.r + sizeOf(i).h).toBeLessThanOrEqual(geo.rows);
      }
    }
    expect(isDefault(cleanDecor({}))).toBe(true);
    expect(isDefault(cleanDecor({ floor: 'grass' }))).toBe(false);
  });

  it('sanitises whatever the host sends', () => {
    expect(cleanItems('nope')).toBeUndefined();
    const many = Array.from({ length: 200 }, (_, i) => ({ id: `i${i}`, k: 'plant' }));
    expect(cleanItems(many)).toHaveLength(MAX_ITEMS);
    const out = cleanItems([
      { id: 'a', k: 'couch', c: -4, r: 1e9, t: 9 },
      { id: 'a', k: 'plant' },
      { id: 'b', k: 'virus' },
      { k: 'plant' },
      { id: 'c', k: 'lamp', c: 'x', r: NaN, t: 'y' },
    ])!;
    expect(out.map((i) => i.id)).toEqual(['a', 'c']);
    expect(out[0]).toMatchObject({ c: 0, r: 200, t: 3 });
    expect(out[1]).toMatchObject({ c: 0, r: 0, t: 0 });
    expect(cleanDecor({ floor: 'lava' }).floor).toBe('wood');
    expect(cleanDecor({ items: [] }).items).toEqual([]);
  });
});
