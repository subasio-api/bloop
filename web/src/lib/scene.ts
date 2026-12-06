/**
 * Geometry of the room scene. You sit at the bottom centre; three elliptical light rings radiate
 * out above you, and everyone else floats on one of them. A saved spot is `{ring, t}`: which ring
 * (0 = front row, closest to you) and how far along the arc (0 = left end, 1 = right end).
 */
export interface Spot {
  ring: number;
  t: number;
}
export type Layout = Record<string, Spot>;

/** How far out each ring is, as a share of the scene's reach. */
export const RINGS = [0.42, 0.72, 1] as const;
const THETA_MIN = (18 * Math.PI) / 180;
const THETA_MAX = Math.PI - THETA_MIN;

export interface Geo {
  W: number;
  H: number;
  /** Where you sit. */
  cx: number;
  cy: number;
  /** Horizontal and vertical reach of the outermost ring. */
  ax: number;
  ay: number;
  phone: boolean;
}

export const YOU_SIZE = 64;

/** `people` is how many orbs must fit; a phone's scene grows taller to hold more of them. */
export function geometry(W: number, people = 10): Geo {
  const phone = W < 560;
  const H = phone ? Math.min(620, 400 + people * 24) : 480;
  const cx = W / 2;
  const cy = H - 70;
  return {
    W,
    H,
    cx,
    cy,
    ax: Math.max(60, W / 2 - (phone ? 40 : 56)),
    ay: Math.max(80, cy - 60),
    phone,
  };
}

/** Orb size per ring: the front row is bigger, and nothing goes under 56px. */
export const sizeOf = (g: Geo, ring: number) => (g.phone ? [68, 62, 56] : [84, 72, 64])[ring] ?? 56;
export const labelWidth = (g: Geo) => (g.phone ? 68 : 96);

export interface Pt {
  x: number;
  y: number;
}

export function pointAt(g: Geo, ring: number, t: number): Pt {
  const th = THETA_MIN + (THETA_MAX - THETA_MIN) * t;
  return {
    x: g.cx + RINGS[ring] * g.ax * Math.cos(th),
    // Squashed so a ring reads as a curve of light, with the "up" direction on screen.
    y: g.cy - RINGS[ring] * g.ay * Math.sin(th),
  };
}

/** The ring and arc position closest to a point in the scene (where an orb was dropped). */
export function nearest(g: Geo, x: number, y: number): Spot {
  const dx = (x - g.cx) / g.ax;
  const dy = Math.max(0, (g.cy - y) / g.ay);
  const rho = Math.hypot(dx, dy);
  const th = Math.atan2(dy, dx);
  let ring = 0;
  for (let i = 1; i < RINGS.length; i++)
    if (Math.abs(RINGS[i] - rho) < Math.abs(RINGS[ring] - rho)) ring = i;
  const t = Math.min(1, Math.max(0, (th - THETA_MIN) / (THETA_MAX - THETA_MIN)));
  return { ring, t };
}

export interface Placed extends Pt {
  ring: number;
  size: number;
}

/**
 * Turns wished-for spots into non-overlapping positions. People with a saved spot are placed first
 * (front row first); the rest are spread along the middle ring. If a spot is taken, the orb slides
 * along the ring to the nearest free place, then moves out a ring.
 */
export function place(
  g: Geo,
  items: { id: string; spot?: Spot }[],
): Record<string, Placed> {
  const lw = labelWidth(g);
  const taken: (Pt & { size: number })[] = [{ x: g.cx, y: g.cy, size: YOU_SIZE }];
  const hits = (p: Pt, size: number) =>
    taken.some(
      (o) => Math.abs(o.x - p.x) < lw && Math.abs(o.y - p.y) < (o.size + size) / 2 + 26,
    );

  const free = items.filter((i) => !i.spot);
  const wished = items
    .filter((i) => i.spot)
    .map((i) => ({ id: i.id, ring: i.spot!.ring, t: i.spot!.t }))
    .sort((a, b) => a.ring - b.ring || a.t - b.t || (a.id < b.id ? -1 : 1));
  free.forEach((f, i) => wished.push({ id: f.id, ring: 1, t: (i + 0.5) / free.length }));

  const out: Record<string, Placed> = {};
  for (const w of wished) {
    let spot: Placed | undefined;
    // Same ring first, then further out, then closer in.
    const all = RINGS.map((_, r) => r);
    const order = [...all.filter((r) => r >= w.ring), ...all.filter((r) => r < w.ring).reverse()];
    for (const ring of order) {
      if (spot) break;
      const size = sizeOf(g, ring);
      // Try the wished t first, then slide outwards from it in small steps, left and right.
      for (let k = 0; k <= 200 && !spot; k++) {
        for (const sign of k ? [1, -1] : [1]) {
          const t = w.t + sign * k * 0.01;
          if (t < 0 || t > 1) continue;
          const p = pointAt(g, ring, t);
          if (!hits(p, size)) {
            spot = { ...p, ring, size };
            break;
          }
        }
      }
    }
    // A full room: better a little overlap than an orb that can't be reached.
    if (!spot) {
      const ring = Math.min(w.ring, RINGS.length - 1);
      spot = { ...pointAt(g, ring, w.t), ring, size: sizeOf(g, ring) };
    }
    taken.push(spot);
    out[w.id] = spot;
  }
  return out;
}
