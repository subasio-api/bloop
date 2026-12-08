/** Tic-tac-toe: the host plays X. */
import { tttMove, tttResult, type Mark } from '../games.ts';
import { again } from './rounds.ts';
import type { Game, GameMsg, GameSession } from './session.ts';

const markOf = (g: Game, key: string): Mark => (key === g.host ? 'X' : 'O');

function apply(s: GameSession, g: Game, from: string, i: unknown): boolean {
  const mark = markOf(g, from);
  const board = tttMove(g.board, g.turn, mark, i);
  if (!board) return false;
  const res = tttResult(board);
  const change: Partial<Game> = { board, turn: mark === 'X' ? 'O' : 'X' };
  if (res) {
    change.round = 'done';
    change.winner = res === 'draw' ? 'draw' : from;
    if (res !== 'draw') change.scores = { ...g.scores, [from]: (g.scores[from] ?? 0) + 1 };
  }
  s.set(change);
  return true;
}

export function tttPlay(s: GameSession, i: number) {
  const g = s.game;
  if (!g || g.kind !== 'ttt' || g.phase !== 'play') return;
  if (apply(s, g, s.io.me(), i)) s.io.send(s.others(g), { id: g.id, op: 'move', i });
}

export function tttOn(s: GameSession, g: Game, from: string, m: GameMsg) {
  if (m.op === 'move') apply(s, g, from, m.i);
  else if (m.op === 'again') again(s, g);
}
