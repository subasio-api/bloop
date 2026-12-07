import { FLOORS, cleanItems, type Floor, type Furn } from './furniture.ts';

/**
 * How a room looks: a wallpaper, the colour of the light rings and some stickers.
 * The host's style is sent to everyone over the encrypted data channel, so whatever arrives is
 * untrusted input: `cleanDecor` rebuilds it from known values only.
 */
export const WALLPAPERS = [
  'none',
  'space',
  'sunset',
  'ocean',
  'neon',
  'forest',
  'sky',
  'arcade',
  'paper',
] as const;
export type Wallpaper = (typeof WALLPAPERS)[number];

export const WALLPAPER_NAMES: Record<Wallpaper, string> = {
  none: 'Plain',
  space: 'Space',
  sunset: 'Sunset',
  ocean: 'Ocean',
  neon: 'Neon grid',
  forest: 'Forest',
  sky: 'Cloud sky',
  arcade: 'Retro arcade',
  paper: 'Paper craft',
};

export const STICKERS = [
  'plant',
  'lamp',
  'rug',
  'poster',
  'beanbag',
  'arcade',
  'disco',
  'bookshelf',
  'lights',
  'cactus',
  'record',
  'fishtank',
  'neonsign',
  'balloon',
  'pizza',
  'trophy',
] as const;
export type StickerKind = (typeof STICKERS)[number];

export const STICKER_NAMES: Record<StickerKind, string> = {
  plant: 'Plant',
  lamp: 'Lamp',
  rug: 'Rug',
  poster: 'Poster',
  beanbag: 'Beanbag',
  arcade: 'Arcade cabinet',
  disco: 'Disco ball',
  bookshelf: 'Bookshelf',
  lights: 'Fairy lights',
  cactus: 'Cactus',
  record: 'Record player',
  fishtank: 'Fish tank',
  neonsign: 'Neon sign',
  balloon: 'Balloon',
  pizza: 'Pizza box',
  trophy: 'Trophy',
};

/** CSS colour tokens the rings can use (they follow the theme). */
export const RING_COLORS = ['cyan', 'violet', 'pink', 'coral', 'sunny', 'lime', 'mint'] as const;
export type RingColor = (typeof RING_COLORS)[number];

export interface Sticker {
  id: string;
  k: StickerKind;
  /** Centre, as a share of the scene's width and height (0..1). */
  x: number;
  y: number;
  /** Width as a share of the scene's width. */
  s: number;
  /** Rotation in degrees. */
  r: number;
}

export interface Decor {
  wall: Wallpaper;
  ring: RingColor;
  stickers: Sticker[];
  /** Floor material. */
  floor: Floor;
  /** Furniture on the grid. Undefined means the starter room, laid out to fit each screen. */
  items?: Furn[];
}

export const MAX_STICKERS = 40;
export const SIZE_MIN = 0.06;
export const SIZE_MAX = 0.4;
export const SIZE_DEFAULT = 0.14;

export const DEFAULT_DECOR: Decor = { wall: 'none', ring: 'cyan', stickers: [], floor: 'wood' };

export const isDefault = (d: Decor) =>
  d.wall === 'none' &&
  d.ring === 'cyan' &&
  d.stickers.length === 0 &&
  d.floor === 'wood' &&
  !d.items;

const clamp = (n: unknown, lo: number, hi: number, fallback: number) =>
  typeof n === 'number' && Number.isFinite(n) ? Math.min(hi, Math.max(lo, n)) : fallback;

/** Rebuilds a decor from anything: unknown values fall back, numbers are clamped, extras dropped. */
export function cleanDecor(raw: unknown): Decor {
  const d = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  const wall = WALLPAPERS.includes(d.wall as Wallpaper) ? (d.wall as Wallpaper) : 'none';
  const ring = RING_COLORS.includes(d.ring as RingColor) ? (d.ring as RingColor) : 'cyan';
  const list = Array.isArray(d.stickers) ? d.stickers.slice(0, MAX_STICKERS) : [];
  const seen = new Set<string>();
  const stickers: Sticker[] = [];
  for (const item of list) {
    const s = (item && typeof item === 'object' ? item : {}) as Record<string, unknown>;
    if (!STICKERS.includes(s.k as StickerKind)) continue;
    const id = typeof s.id === 'string' ? s.id.slice(0, 40) : '';
    if (!id || seen.has(id)) continue;
    seen.add(id);
    stickers.push({
      id,
      k: s.k as StickerKind,
      x: clamp(s.x, 0, 1, 0.5),
      y: clamp(s.y, 0, 1, 0.5),
      s: clamp(s.s, SIZE_MIN, SIZE_MAX, SIZE_DEFAULT),
      r: clamp(s.r, -360, 360, 0),
    });
  }
  const floor = FLOORS.includes(d.floor as Floor) ? (d.floor as Floor) : 'wood';
  const items = cleanItems(d.items);
  return items ? { wall, ring, stickers, floor, items } : { wall, ring, stickers, floor };
}

/** Where the next sticker goes: spread across the scene so new ones don't stack on each other. */
export function nextSpot(count: number): { x: number; y: number } {
  const col = count % 5;
  const row = Math.floor(count / 5) % 3;
  return { x: 0.12 + col * 0.19, y: 0.16 + row * 0.2 };
}

export function addSticker(d: Decor, k: StickerKind, id: string): Decor {
  if (d.stickers.length >= MAX_STICKERS) return d;
  const { x, y } = nextSpot(d.stickers.length);
  return { ...d, stickers: [...d.stickers, { id, k, x, y, s: SIZE_DEFAULT, r: 0 }] };
}

export function updateSticker(d: Decor, id: string, change: Partial<Omit<Sticker, 'id' | 'k'>>): Decor {
  return cleanDecor({
    ...d,
    stickers: d.stickers.map((s) => (s.id === id ? { ...s, ...change } : s)),
  });
}

export const removeSticker = (d: Decor, id: string): Decor => ({
  ...d,
  stickers: d.stickers.filter((s) => s.id !== id),
});
