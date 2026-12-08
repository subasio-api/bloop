/** Another round of tic-tac-toe or rock paper scissors. */
import { emptyBoard } from '../games.ts';
import type { GameSession } from './session.ts';

/** Start another round. Only counts when the last one is finished, so two taps never reset twice. */
export function again(s: GameSession, g = s.game) {
  if (!g || g.phase !== 'play' || g.round !== 'done') return;
  if (g.kind !== 'ttt' && g.kind !== 'rps') return;
  s.set({
    round: 'on',
    winner: undefined,
    board: emptyBoard(),
    turn: 'X',
    pick: undefined,
    salt: undefined,
    commits: {},
    reveals: {},
  });
}

export function askAgain(s: GameSession) {
  const g = s.game;
  if (!g || g.round !== 'done') return;
  s.io.send(s.others(g), { id: g.id, op: 'again' });
  again(s, g);
}
