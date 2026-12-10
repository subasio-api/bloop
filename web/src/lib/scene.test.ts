import { describe, expect, it } from 'vitest';
import {
  DESK_COLS,
  WALL_ROWS,
  backSpot,
  cleanLayout,
  closerSpot,
  geometry,
  nearestFree,
  overlaps,
  place,
  snap,
} from './scene.ts';

describe('bring closer / move to back', () => {
  const g = geometry(1200, 4);
  it('closer is the free spot nearest you; back is in the top row', () => {
    const taken = [g.you];
    const near = closerSpot(g, taken)!;
    expect(overlaps(near, g.you)).toBe(false);
    const back = backSpot(g, { c: 0, r: g.you.r }, taken)!;
    expect(back.r).toBe(WALL_ROWS);
    expect(back.c).toBe(0);
  });
  it('back slides sideways when the spot behind is taken', () => {
    const back = backSpot(g, { c: 0, r: 5 }, [g.you, { c: 0, r: WALL_ROWS }])!;
    expect(overlaps(back, { c: 0, r: WALL_ROWS })).toBe(false);
  });
});

describe('fitting the room on one screen', () => {
  it('keeps the usual cells and drops spare rows first', () => {
    const g = geometry(1088, 2, 480);
    expect(g.cell).toBe(64);
    expect(g.rows).toBe(7);
    expect(g.H).toBeLessThanOrEqual(480);
  });

  it('shrinks the cells on a short screen, but never below 56 px', () => {
    const g = geometry(982, 2, 348);
    expect(g.H).toBeLessThanOrEqual(348);
    expect(g.cell).toBeGreaterThanOrEqual(56);
    expect(geometry(982, 2, 0).cell).toBeGreaterThanOrEqual(56);
  });

  it('still makes room for every desk when they cannot fit the height', () => {
    const g = geometry(366, 6, 0);
    expect(g.rows).toBeGreaterThanOrEqual(10);
  });
});

describe('top-down room geometry', () => {
  for (const W of [360, 390, 800, 1200]) {
    const g = geometry(W, 8);

    it(`you sit at the bottom centre at ${W}px`, () => {
      expect(Math.abs(g.you.c + DESK_COLS / 2 - g.cols / 2)).toBeLessThanOrEqual(0.5);
      expect(g.you.r + 2).toBeLessThanOrEqual(g.rows);
      expect(g.you.r).toBeGreaterThan(g.rows / 2);
    });

    it(`seats 8 people without overlaps, all inside the room, at ${W}px`, () => {
      const placed = Object.values(place(g, Array.from({ length: 8 }, (_, i) => ({ id: `p${i}` }))));
      expect(placed).toHaveLength(8);
      for (const p of placed) {
        expect(p.c).toBeGreaterThanOrEqual(0);
        expect(p.c + DESK_COLS).toBeLessThanOrEqual(g.cols);
        expect(p.r).toBeGreaterThanOrEqual(WALL_ROWS);
        expect(p.y + p.h).toBeLessThanOrEqual(g.H + 1);
        expect(overlaps(p, g.you)).toBe(false);
      }
      for (let i = 0; i < placed.length; i++)
        for (let j = i + 1; j < placed.length; j++) expect(overlaps(placed[i], placed[j])).toBe(false);
    });
  }

  it('keeps a saved spot when it is free', () => {
    const g = geometry(900);
    const placed = place(g, [{ id: 'a', spot: { c: 2, r: 2 } }, { id: 'b' }]);
    expect(placed.a.c).toBe(2);
    expect(placed.a.r).toBe(2);
    expect(overlaps(placed.a, placed.b)).toBe(false);
  });

  it('slides a desk to the nearest free spot when two want the same one', () => {
    const g = geometry(900);
    const placed = place(g, [
      { id: 'a', spot: { c: 4, r: 3 } },
      { id: 'b', spot: { c: 4, r: 3 } },
    ]);
    expect(overlaps(placed.a, placed.b)).toBe(false);
    expect(Math.abs(placed.a.c - placed.b.c) + Math.abs(placed.a.r - placed.b.r)).toBeLessThan(6);
  });

  it('never puts anyone on your desk, even when asked', () => {
    const g = geometry(600);
    const placed = place(g, [{ id: 'a', spot: g.you }]);
    expect(overlaps(placed.a, g.you)).toBe(false);
  });

  it('snaps a dropped desk to the grid and keeps it inside the room', () => {
    const g = geometry(900);
    const s = snap(g, 2.4 * g.cell, 3.6 * g.cell);
    expect(s).toEqual({ c: 2, r: 4 });
    expect(snap(g, -500, -500)).toEqual({ c: 0, r: WALL_ROWS });
    const far = snap(g, 99999, 99999);
    expect(far.c).toBe(g.cols - DESK_COLS);
    expect(far.r).toBe(g.rows - 2);
  });

  it('nearestFree returns the wish itself when it is free', () => {
    const g = geometry(900);
    expect(nearestFree(g, { c: 1, r: 1 }, [g.you])).toEqual({ c: 1, r: 1 });
  });

  it('the default seats put the first guest right in front of you', () => {
    const g = geometry(900);
    const p = place(g, [{ id: 'a' }]).a;
    expect(p.r).toBeLessThan(g.you.r + 1);
    expect(Math.abs(p.c - g.you.c)).toBeLessThanOrEqual(DESK_COLS);
  });

  it('the first guests sit beside you in your row, and eight guests need only two rows', () => {
    const g2 = geometry(1086, 2, 450);
    const two = place(g2, [{ id: 'a' }, { id: 'b' }]);
    expect(two.a.r).toBe(g2.you.r);
    expect(two.b.r).toBe(g2.you.r);
    const g8 = geometry(1086, 8, 450);
    const ids = Array.from({ length: 8 }, (_, i) => ({ id: `p${i}` }));
    const rows = new Set(Object.values(place(g8, ids)).map((p) => p.r));
    expect(rows.size).toBe(2);
  });

  it('a narrow phone room still seats two desks across', () => {
    const g = geometry(366, 4, 450);
    const placed = place(g, [{ id: 'a' }, { id: 'b' }]);
    expect(placed.a.r).toBe(placed.b.r);
    expect(placed.a.c).not.toBe(placed.b.c);
  });

  it('cleanLayout drops old ring spots and junk', () => {
    expect(
      cleanLayout({ a: { ring: 1, t: 0.5 }, b: { c: 2.4, r: 3 }, c: null, d: { c: 'x', r: 1 } }),
    ).toEqual({ b: { c: 2, r: 3 } });
    expect(cleanLayout(null)).toEqual({});
    expect(cleanLayout([1, 2])).toEqual({});
  });
});
