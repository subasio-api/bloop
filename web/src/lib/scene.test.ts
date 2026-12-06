import { describe, expect, it } from 'vitest';
import { geometry, labelWidth, nearest, place, pointAt } from './scene.ts';

describe('room scene geometry', () => {
  for (const W of [360, 800, 1200]) {
    const g = geometry(W);

    it(`nearest() inverts pointAt() at ${W}px`, () => {
      for (const ring of [0, 1, 2])
        for (const t of [0.1, 0.5, 0.9]) {
          const p = pointAt(g, ring, t);
          const s = nearest(g, p.x, p.y);
          expect(s.ring).toBe(ring);
          expect(s.t).toBeCloseTo(t, 5);
        }
    });

    it(`places 10 people without overlaps at ${W}px`, () => {
      const items = Array.from({ length: 10 }, (_, i) => ({ id: `p${i}` }));
      const placed = place(g, items);
      const list = Object.values(placed);
      expect(list).toHaveLength(10);
      for (const p of list) {
        expect(p.x).toBeGreaterThan(0);
        expect(p.x).toBeLessThan(g.W);
        expect(p.size).toBeGreaterThanOrEqual(56);
      }
      for (let i = 0; i < list.length; i++)
        for (let j = i + 1; j < list.length; j++) {
          const a = list[i];
          const b = list[j];
          const clear =
            Math.abs(a.x - b.x) >= labelWidth(g) ||
            Math.abs(a.y - b.y) >= (a.size + b.size) / 2 + 26;
          expect(clear).toBe(true);
        }
    });
  }

  it('keeps a saved spot when it is free, and the front row is the closest ring', () => {
    const g = geometry(800);
    const placed = place(g, [
      { id: 'a', spot: { ring: 0, t: 0.5 } },
      { id: 'b' },
    ]);
    expect(placed.a.ring).toBe(0);
    expect(placed.b.ring).toBe(1);
    expect(placed.a.size).toBeGreaterThan(placed.b.size);
    expect(placed.a.y).toBeGreaterThan(placed.b.y);
  });

  it('slides a person to a free place when two want the same spot', () => {
    const g = geometry(800);
    const placed = place(g, [
      { id: 'a', spot: { ring: 0, t: 0.5 } },
      { id: 'b', spot: { ring: 0, t: 0.5 } },
    ]);
    expect(Math.abs(placed.a.x - placed.b.x)).toBeGreaterThanOrEqual(labelWidth(g));
  });

  it('never puts anyone on top of you', () => {
    const g = geometry(360);
    const placed = place(g, [{ id: 'a', spot: { ring: 0, t: 0 } }]);
    expect(Math.hypot(placed.a.x - g.cx, placed.a.y - g.cy)).toBeGreaterThan(64);
  });
});
