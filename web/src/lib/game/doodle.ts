/** Doodle board: strokes shared as they are finished. */
import { cleanStroke, MAX_STROKES, type Stroke } from '../games.ts';
import type { GameMsg, GameSession } from './session.ts';

function addStroke(s: GameSession, raw: unknown) {
  const stroke = cleanStroke(raw);
  if (!stroke) return;
  s.set((g) => ({ strokes: [...g.strokes, stroke].slice(-MAX_STROKES) }));
}

export function doodleStroke(s: GameSession, stroke: Stroke) {
  const g = s.game;
  if (!g || g.kind !== 'doodle' || g.phase !== 'play') return;
  addStroke(s, stroke);
  s.io.send(s.others(g), { id: g.id, op: 'stroke', s: stroke });
}

export function doodleClear(s: GameSession) {
  const g = s.game;
  if (!g || g.kind !== 'doodle' || g.phase !== 'play') return;
  s.set({ strokes: [] });
  s.io.send(s.others(g), { id: g.id, op: 'clear' });
}

export function doodleOn(s: GameSession, m: GameMsg) {
  if (m.op === 'stroke') addStroke(s, m.s);
  else if (m.op === 'clear') s.set({ strokes: [] });
}
