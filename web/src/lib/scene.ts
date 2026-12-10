/**
 * Geometry of the top-down room. The floor is a grid of square cells. Every desk covers
 * DESK_COLS x DESK_ROWS cells; you sit at the bottom centre, and the top row is the wall
 * (window and door). A saved spot is the desk's top-left cell, `{c, r}`.
 */
export interface Spot {
  c: number;
  r: number;
}
export type Layout = Record<string, Spot>;

export const DESK_COLS = 3;
export const DESK_ROWS = 2;
/** Rows at the top that belong to the wall. */
export const WALL_ROWS = 1;

export interface Geo {
  W: number;
  H: number;
  cols: number;
  rows: number;
  /** Side of one floor cell in px. */
  cell: number;
  /** Where you sit (desk's top-left cell). */
  you: Spot;
  phone: boolean;
}

/**
 * `people` is how many desks must fit; a phone's room grows taller to hold more of them.
 * With `maxH` the room tries to be no taller than that: fewer spare rows first, then slightly
 * smaller cells (never so small that a desk's contents stop fitting).
 */
export function geometry(W: number, people = 6, maxH = Infinity): Geo {
  for (let size = 64; ; size -= 4) {
    const cols = Math.max(6, Math.floor(W / size));
    const cell = W / cols;
    const perRow = Math.max(1, Math.floor(cols / DESK_COLS));
    const need = WALL_ROWS + Math.ceil(people / perRow) * DESK_ROWS + DESK_ROWS + 1;
    // Eight rows when there is height for them, never fewer than six or than the desks need.
    const rows = Math.max(6, need, Math.min(8, Math.floor(maxH / cell)));
    if (rows * cell > maxH && size > 56) continue;
    return {
      W,
      H: Math.round(rows * cell),
      cols,
      rows,
      cell,
      you: { c: Math.floor((cols - DESK_COLS) / 2), r: rows - DESK_ROWS - 1 },
      phone: W < 560,
    };
  }
}

export interface Placed extends Spot {
  /** Top-left corner and size of the desk in px. */
  x: number;
  y: number;
  w: number;
  h: number;
}

export function rectOf(g: Geo, s: Spot): Placed {
  return {
    ...s,
    x: s.c * g.cell,
    y: s.r * g.cell,
    w: DESK_COLS * g.cell,
    h: DESK_ROWS * g.cell,
  };
}

const finite = (n: unknown): n is number => typeof n === 'number' && Number.isFinite(n);

/** Anything from storage: keep only well-formed cells (older versions saved rings, which are dropped). */
export function cleanLayout(raw: unknown): Layout {
  const out: Layout = {};
  if (!raw || typeof raw !== 'object') return out;
  for (const [k, v] of Object.entries(raw as Record<string, unknown>)) {
    const s = v as Partial<Spot> | null;
    if (s && finite(s.c) && finite(s.r)) out[k] = { c: Math.round(s.c), r: Math.round(s.r) };
  }
  return out;
}

function clampSpot(g: Geo, s: Spot): Spot {
  return {
    c: Math.min(g.cols - DESK_COLS, Math.max(0, Math.round(s.c))),
    r: Math.min(g.rows - DESK_ROWS, Math.max(WALL_ROWS, Math.round(s.r))),
  };
}

/** Two desks overlap when they are closer than one desk apart in both directions. */
export const overlaps = (a: Spot, b: Spot) =>
  Math.abs(a.c - b.c) < DESK_COLS && Math.abs(a.r - b.r) < DESK_ROWS;

/** The free desk spot closest to `want` (itself when it is free). */
export function nearestFree(g: Geo, want: Spot, taken: Spot[]): Spot | undefined {
  const w = clampSpot(g, want);
  let best: Spot | undefined;
  let bestD = Infinity;
  for (let r = WALL_ROWS; r <= g.rows - DESK_ROWS; r++)
    for (let c = 0; c <= g.cols - DESK_COLS; c++) {
      const s = { c, r };
      if (taken.some((t) => overlaps(t, s))) continue;
      const d = (c - w.c) ** 2 + (r - w.r) ** 2;
      if (d < bestD) {
        best = s;
        bestD = d;
      }
    }
  return best;
}

/** The cell a point (top-left of a dropped desk, in scene px) snaps to. */
export function snap(g: Geo, x: number, y: number): Spot {
  return clampSpot(g, { c: x / g.cell, r: y / g.cell });
}

/** Default seats: rows of desks around you, nearest to you first, centred on your column. */
function defaultSeats(g: Geo): Spot[] {
  const seats: Spot[] = [];
  // Columns line up with your desk, so the desks beside you touch yours. A narrow phone room can't
  // spare that (one desk per row), so there the pair of columns is centred instead.
  const across = (from: number) => Math.floor((g.cols - from) / DESK_COLS);
  const aligned = g.you.c % DESK_COLS;
  const startC = across(aligned) >= 2 ? aligned : Math.floor((g.cols - across(0) * DESK_COLS) / 2);
  for (let r = g.you.r; r >= WALL_ROWS; r -= DESK_ROWS)
    for (let c = startC; c + DESK_COLS <= g.cols; c += DESK_COLS) seats.push({ c, r });
  // The room is wide and short, and a desk's name tag hangs below it: fill your row sideways before a
  // second row (a row above costs more than a column), so small rooms look spread out, not stacked.
  const dist = (s: Spot) => Math.hypot((s.c - g.you.c) * 0.8, (s.r - g.you.r) * 2);
  return seats.sort((a, b) => dist(a) - dist(b) || a.r - b.r || a.c - b.c);
}

/**
 * Turns wished-for spots into non-overlapping desks. People with a saved spot go first (top-left
 * order); a taken spot slides to the nearest free one. Everyone else takes the next default seat.
 * Nobody ever sits on your desk, and desks never overlap.
 */
export function place(
  g: Geo,
  items: { id: string; spot?: Spot }[],
): Record<string, Placed> {
  const taken: Spot[] = [g.you];
  const out: Record<string, Placed> = {};
  const put = (id: string, s: Spot | undefined) => {
    if (!s) return;
    taken.push(s);
    out[id] = rectOf(g, s);
  };

  const saved = items
    .filter((i) => i.spot)
    .sort((a, b) => a.spot!.r - b.spot!.r || a.spot!.c - b.spot!.c || (a.id < b.id ? -1 : 1));
  for (const i of saved) put(i.id, nearestFree(g, i.spot!, taken) ?? clampSpot(g, i.spot!));

  const seats = defaultSeats(g);
  for (const i of items.filter((i) => !i.spot)) {
    const seat = seats.find((s) => !taken.some((t) => overlaps(t, s)));
    // A full room: take the nearest gap, or share the last seat rather than be unreachable.
    put(i.id, seat ?? nearestFree(g, g.you, taken) ?? seats[seats.length - 1] ?? g.you);
  }
  return out;
}

/** "Bring closer": the free desk spot nearest to yours. */
export const closerSpot = (g: Geo, taken: Spot[]) => nearestFree(g, g.you, taken);

/** "Move to back": the free spot nearest the wall, keeping the desk's column. */
export const backSpot = (g: Geo, from: Spot, taken: Spot[]) =>
  nearestFree(g, { c: from.c, r: WALL_ROWS }, taken);

/** Where a new arrival walks in from: the door, at the top-left of the wall. */
export const doorAt = (g: Geo) => ({ x: g.cell * 0.9, y: g.cell * 0.5 });
