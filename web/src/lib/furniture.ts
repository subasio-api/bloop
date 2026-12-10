/**
 * Furniture for the top-down room. Items sit on the same grid as the desks: a position is the
 * top-left cell `{c, r}`, a turn is 0..3 quarter turns. Everything that arrives from the host is
 * untrusted, so `cleanItems` rebuilds it from known kinds and whole numbers only.
 */
import { WALL_ROWS, type Geo } from './scene.ts';

export const FLOORS = ['wood', 'tile', 'carpet', 'concrete', 'grass'] as const;
export type Floor = (typeof FLOORS)[number];
export const FLOOR_NAMES: Record<Floor, string> = {
  wood: 'Wood',
  tile: 'Tile',
  carpet: 'Carpet',
  concrete: 'Concrete',
  grass: 'Grass',
};

interface Def {
  name: string;
  /** Footprint in cells before turning. */
  w: number;
  h: number;
  /** Lies flat on the floor: desks and other items may sit on top of it. */
  flat?: boolean;
  /** Hangs on the wall: it only goes on the wall row. */
  wall?: boolean;
}

export const FURNITURE = {
  'rug-round': { name: 'Round rug', w: 3, h: 3, flat: true },
  'rug-rect': { name: 'Rug', w: 4, h: 3, flat: true },
  plant: { name: 'Plant', w: 1, h: 1 },
  'tall-plant': { name: 'Tall plant', w: 1, h: 1 },
  lamp: { name: 'Floor lamp', w: 1, h: 1 },
  bookshelf: { name: 'Bookshelf', w: 2, h: 1 },
  couch: { name: 'Couch', w: 3, h: 1 },
  beanbag: { name: 'Beanbag', w: 1, h: 1 },
  'coffee-table': { name: 'Coffee table', w: 2, h: 1 },
  whiteboard: { name: 'Whiteboard', w: 2, h: 1, wall: true },
  poster: { name: 'Poster', w: 1, h: 1, wall: true },
  arcade: { name: 'Arcade cabinet', w: 1, h: 1 },
  fishtank: { name: 'Fish tank', w: 2, h: 1 },
  record: { name: 'Record player', w: 1, h: 1 },
  'game-table': { name: 'Game table', w: 2, h: 2 },
} as const satisfies Record<string, Def>;
export type FurnKind = keyof typeof FURNITURE;
export const FURN_KINDS = Object.keys(FURNITURE) as FurnKind[];

export interface Furn {
  id: string;
  k: FurnKind;
  c: number;
  r: number;
  /** Quarter turns, 0..3. */
  t: number;
}

export const MAX_ITEMS = 40;

const def = (k: FurnKind): Def => FURNITURE[k];

/** Footprint in cells after turning (wall items never turn). */
export function sizeOf(f: Pick<Furn, 'k' | 't'>): { w: number; h: number } {
  const d = def(f.k);
  return d.wall || f.t % 2 === 0 ? { w: d.w, h: d.h } : { w: d.h, h: d.w };
}

const isFlat = (k: FurnKind) => !!def(k).flat;

/** Keeps an item inside the room (wall items on the wall row, everything else on the floor). */
export function clampItem(g: Geo, f: Furn): Furn {
  const { w, h } = sizeOf(f);
  const wall = !!def(f.k).wall;
  const c = Math.min(Math.max(0, g.cols - w), Math.max(0, Math.round(f.c)));
  const r = wall ? 0 : Math.min(Math.max(WALL_ROWS, g.rows - h), Math.max(WALL_ROWS, Math.round(f.r)));
  return { ...f, c, r, t: wall ? 0 : ((Math.round(f.t) % 4) + 4) % 4 };
}

interface Box {
  c: number;
  r: number;
  w: number;
  h: number;
}
const hit = (a: Box, b: Box) =>
  a.c < b.c + b.w && b.c < a.c + a.w && a.r < b.r + b.h && b.r < a.r + a.h;
const boxOf = (f: Furn): Box => ({ c: f.c, r: f.r, ...sizeOf(f) });

/**
 * Can `f` stand here? Rugs may go anywhere. Anything else must not overlap a desk (`desks` are
 * desk boxes in cells, yours included) or another solid item; a wall item only needs a free wall slot.
 */
export function fits(g: Geo, f: Furn, items: Furn[], desks: Box[]): boolean {
  const c = clampItem(g, f);
  if (c.c !== f.c || c.r !== f.r) return false;
  if (isFlat(f.k)) return true;
  const me = boxOf(f);
  const wall = !!def(f.k).wall;
  if (!wall && desks.some((d) => hit(me, d))) return false;
  return !items.some((o) => o.id !== f.id && !isFlat(o.k) && !!def(o.k).wall === wall && hit(me, boxOf(o)));
}

/** The free spot nearest to `want` where `f` fits, or undefined when the room is full. */
export function freeSpotFor(g: Geo, f: Furn, items: Furn[], desks: Box[]): Furn | undefined {
  const { w, h } = sizeOf(f);
  const wall = !!def(f.k).wall;
  const want = clampItem(g, f);
  let best: Furn | undefined;
  let bestD = Infinity;
  const rows = wall ? [0] : Array.from({ length: Math.max(0, g.rows - h - WALL_ROWS + 1) }, (_, i) => WALL_ROWS + i);
  for (const r of rows)
    for (let c = 0; c <= g.cols - w; c++) {
      const cand = { ...f, c, r };
      if (!fits(g, cand, items, desks)) continue;
      const d = (c - want.c) ** 2 + (r - want.r) ** 2;
      if (d < bestD) {
        best = cand;
        bestD = d;
      }
    }
  return best;
}

/** A nice room to start with: a rug under the desks, a plant by the door side and a lamp. */
export function starterItems(g: Geo): Furn[] {
  const rugW = FURNITURE['rug-rect'].w;
  const mid = Math.floor((g.cols - rugW) / 2);
  return [
    { id: 'starter-rug', k: 'rug-rect', c: mid, r: Math.max(WALL_ROWS, g.you.r - 2), t: 0 },
    { id: 'starter-plant', k: 'plant', c: 0, r: WALL_ROWS, t: 0 },
    { id: 'starter-lamp', k: 'lamp', c: g.cols - 1, r: WALL_ROWS, t: 0 },
  ].map((f) => clampItem(g, f as Furn));
}

const int = (n: unknown, lo: number, hi: number, fallback: number) =>
  typeof n === 'number' && Number.isFinite(n) ? Math.min(hi, Math.max(lo, Math.round(n))) : fallback;

/** Rebuilds a list from anything: unknown kinds and duplicate ids are dropped, numbers clamped, extras cut. */
export function cleanItems(raw: unknown): Furn[] | undefined {
  if (!Array.isArray(raw)) return undefined;
  const seen = new Set<string>();
  const out: Furn[] = [];
  for (const item of raw.slice(0, MAX_ITEMS)) {
    const o = (item && typeof item === 'object' ? item : {}) as Record<string, unknown>;
    if (typeof o.k !== 'string' || !FURN_KINDS.includes(o.k as FurnKind)) continue;
    const id = typeof o.id === 'string' ? o.id.slice(0, 40) : '';
    if (!id || seen.has(id)) continue;
    seen.add(id);
    out.push({
      id,
      k: o.k as FurnKind,
      c: int(o.c, 0, 200, 0),
      r: int(o.r, 0, 200, 0),
      t: int(o.t, 0, 3, 0),
    });
  }
  return out;
}
