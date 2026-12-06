/**
 * Pure rules for the minigames. Nothing here touches the network or the page, so it is easy to test.
 * Every game message travels over the encrypted data channel (see `gameCtl.ts`); the server never sees one.
 */
import { blake3 } from '@noble/hashes/blake3.js';

export type GameKind = 'ttt' | 'rps' | 'react' | 'doodle';

export const GAMES: Record<
  GameKind,
  { label: string; blurb: string; min: number; max: number; wholeRoom: boolean }
> = {
  ttt: { label: 'Tic-tac-toe', blurb: 'Three in a row wins', min: 2, max: 2, wholeRoom: false },
  rps: { label: 'Rock paper scissors', blurb: 'Pick at the same time', min: 2, max: 2, wholeRoom: false },
  react: { label: 'Reaction race', blurb: 'Tap when the room glows', min: 2, max: 8, wholeRoom: true },
  doodle: { label: 'Doodle board', blurb: 'Draw together', min: 1, max: 8, wholeRoom: true },
};

export const isGameKind = (k: unknown): k is GameKind => typeof k === 'string' && k in GAMES;

const hex = (u: Uint8Array) => Array.from(u, (b) => b.toString(16).padStart(2, '0')).join('');
const enc = new TextEncoder();

export function randomHex(bytes = 16): string {
  return hex(crypto.getRandomValues(new Uint8Array(bytes)));
}

// ---- Tic-tac-toe ----

export type Mark = 'X' | 'O';
export type Board = (Mark | null)[];

const LINES = [
  [0, 1, 2], [3, 4, 5], [6, 7, 8],
  [0, 3, 6], [1, 4, 7], [2, 5, 8],
  [0, 4, 8], [2, 4, 6],
];

export const emptyBoard = (): Board => Array(9).fill(null);

/** The winning mark and line, `draw` when the board is full, or undefined while the game goes on. */
export function tttResult(b: Board): { mark: Mark; line: number[] } | 'draw' | undefined {
  for (const line of LINES) {
    const [x, y, z] = line;
    if (b[x] && b[x] === b[y] && b[x] === b[z]) return { mark: b[x]!, line };
  }
  return b.every(Boolean) ? 'draw' : undefined;
}

/** The board after `mark` plays cell `i`, or undefined when that move isn't allowed. */
export function tttMove(b: Board, turn: Mark, mark: Mark, i: unknown): Board | undefined {
  if (mark !== turn || tttResult(b)) return undefined;
  if (typeof i !== 'number' || !Number.isInteger(i) || i < 0 || i > 8 || b[i]) return undefined;
  const next = b.slice();
  next[i] = mark;
  return next;
}

// ---- Rock paper scissors (commit, then reveal) ----

export type RpsMove = 'rock' | 'paper' | 'scissors';
export const RPS_MOVES: RpsMove[] = ['rock', 'paper', 'scissors'];
export const isRpsMove = (m: unknown): m is RpsMove => RPS_MOVES.includes(m as RpsMove);

/** What a player sends first: it fixes their move without showing it. */
export const rpsCommit = (move: RpsMove, salt: string): string => hex(blake3(enc.encode(move + salt)));

/** True when the revealed move and salt are the ones that were committed to. */
export const rpsVerify = (commit: string, move: unknown, salt: unknown): boolean =>
  isRpsMove(move) && typeof salt === 'string' && salt.length <= 64 && rpsCommit(move, salt) === commit;

/** 1 when `a` wins, -1 when `b` wins, 0 for a tie. */
export function rpsOutcome(a: RpsMove, b: RpsMove): 1 | 0 | -1 {
  if (a === b) return 0;
  return (a === 'rock' && b === 'scissors') ||
    (a === 'paper' && b === 'rock') ||
    (a === 'scissors' && b === 'paper')
    ? 1
    : -1;
}

// ---- Reaction race ----

/** A reaction time in milliseconds, or `early` for a tap before the room glowed. */
export type Reaction = number | 'early';

export const REACT_MIN_DELAY = 1500;
export const REACT_MAX_DELAY = 4000;

/** A random wait in [min, max), from the secure random source. */
export function randomDelay(): number {
  const r = crypto.getRandomValues(new Uint32Array(1))[0] / 2 ** 32;
  return Math.round(REACT_MIN_DELAY + r * (REACT_MAX_DELAY - REACT_MIN_DELAY));
}

export const reactCommit = (delay: number, salt: string): string => hex(blake3(enc.encode(`${delay}:${salt}`)));

export const reactVerify = (commit: string, delay: unknown, salt: unknown): boolean =>
  typeof delay === 'number' &&
  Number.isFinite(delay) &&
  typeof salt === 'string' &&
  salt.length <= 64 &&
  reactCommit(delay, salt) === commit;

/** The fastest honest tap. False starts lose, and so does anyone who didn't tap. Undefined when nobody won. */
export function reactWinner(times: Record<string, Reaction>): string | undefined {
  let best: string | undefined;
  for (const [k, t] of Object.entries(times)) {
    if (typeof t !== 'number') continue;
    if (best === undefined || t < (times[best] as number)) best = k;
  }
  return best;
}

/** Accepts a reaction from the network: a sane number of milliseconds or `early`. */
export function cleanReaction(raw: unknown): Reaction | undefined {
  if (raw === 'early') return 'early';
  if (typeof raw !== 'number' || !Number.isFinite(raw)) return undefined;
  return Math.min(60_000, Math.max(0, Math.round(raw)));
}

// ---- Doodle board ----

export const DOODLE_COLORS = ['#1b1b1f', '#e5484d', '#f76b15', '#ffc53d', '#30a46c', '#0091ff', '#8e4ec6', '#e93d82', 'erase'] as const;
export interface Stroke {
  id: string;
  /** One of DOODLE_COLORS; `erase` paints the paper colour. */
  c: string;
  /** Pen width as a fraction of the board width. */
  w: number;
  /** Points as fractions of the board (0 to 1). */
  p: [number, number][];
}
export const MAX_STROKES = 400;
export const MAX_POINTS = 1500;

/** Rebuilds a stroke from anything: unknown colours, bad numbers and oversize lines are dropped or clamped. */
export function cleanStroke(raw: unknown): Stroke | undefined {
  if (!raw || typeof raw !== 'object') return undefined;
  const r = raw as Record<string, unknown>;
  if (typeof r.id !== 'string' || !Array.isArray(r.p)) return undefined;
  const c = (DOODLE_COLORS as readonly string[]).includes(r.c as string) ? (r.c as string) : DOODLE_COLORS[0];
  const w = typeof r.w === 'number' && Number.isFinite(r.w) ? Math.min(0.1, Math.max(0.002, r.w)) : 0.01;
  const p: [number, number][] = [];
  for (const pt of r.p.slice(0, MAX_POINTS)) {
    if (!Array.isArray(pt) || typeof pt[0] !== 'number' || typeof pt[1] !== 'number') continue;
    if (!Number.isFinite(pt[0]) || !Number.isFinite(pt[1])) continue;
    p.push([Math.min(1, Math.max(0, pt[0])), Math.min(1, Math.max(0, pt[1]))]);
  }
  return p.length ? { id: r.id.slice(0, 64), c, w, p } : undefined;
}
