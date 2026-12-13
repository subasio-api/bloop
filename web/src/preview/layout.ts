// Contact sheets and handoffs (item 24): the pure parts. Where each thumbnail goes, and the handoff's names and note.

export interface Cell {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface SheetPlan {
  width: number;
  height: number;
  cols: number;
  /** One cell per picture, left to right, top to bottom. The picture sits above a strip for its name. */
  cells: Cell[];
  /** Height of the name strip under each picture. */
  label: number;
}

const CELL = 240;
const GAP = 12;
const LABEL = 28;
const MAX_COLS = 4;

/** A grid for `count` pictures: up to four across, a gap round and between. Empty for none. */
export function planSheet(count: number): SheetPlan {
  if (count <= 0) return { width: 0, height: 0, cols: 0, cells: [], label: LABEL };
  const cols = Math.min(count, MAX_COLS);
  const rows = Math.ceil(count / cols);
  const cells = Array.from({ length: count }, (_, i) => ({
    x: GAP + (i % cols) * (CELL + GAP),
    y: GAP + Math.floor(i / cols) * (CELL + LABEL + GAP),
    w: CELL,
    h: CELL,
  }));
  return { width: GAP + cols * (CELL + GAP), height: GAP + rows * (CELL + LABEL + GAP), cols, cells, label: LABEL };
}

/** The size a picture takes inside a cell: whole picture, shape kept, centred, never enlarged past the cell. */
export function fitInCell(cell: Cell, width: number, height: number): Cell {
  if (width <= 0 || height <= 0) return { ...cell, w: 0, h: 0 };
  const k = Math.min(cell.w / width, cell.h / height);
  const w = Math.max(1, Math.round(width * k));
  const h = Math.max(1, Math.round(height * k));
  return { x: cell.x + Math.round((cell.w - w) / 2), y: cell.y + Math.round((cell.h - h) / 2), w, h };
}

/** A name that fits a strip of about `chars` characters: the middle is cut and the ending kept. */
export function shortName(name: string, chars = 28): string {
  if (name.length <= chars) return name;
  const keep = Math.max(2, chars - 1);
  const tail = Math.min(8, Math.floor(keep / 2));
  return `${name.slice(0, keep - tail)}…${name.slice(name.length - tail)}`;
}

/** A folder name that passes `lib/relPath.ts`: no slashes, backslashes, control characters or leading dots. */
export function handoffFolder(title: string): string {
  // eslint-disable-next-line no-control-regex
  const clean = title.replace(/[\u0000-\u001f\u007f/\\:*?"<>|]+/g, ' ').replace(/\s+/g, ' ').trim().replace(/^\.+/, '');
  return (clean || 'Handoff').slice(0, 80);
}

/** The "start here" note: what this is, the person's words, and the list of what is in the folder. */
export function startHereNote(title: string, message: string, files: { name: string; size: number }[]): string {
  const lines = [`${title.trim() || 'Handoff'}`, '', 'Everything in this folder was sent together, end to end encrypted, with bloop.'];
  if (message.trim()) lines.push('', message.trim());
  lines.push('', `In this folder (${files.length}):`);
  for (const f of files) lines.push(`- ${f.name}`);
  return `${lines.join('\n')}\n`;
}
