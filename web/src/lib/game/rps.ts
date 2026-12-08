/** Rock paper scissors: everyone commits to a move before anyone shows theirs. */
import { isRpsMove, randomHex, rpsCommit, rpsOutcome, rpsVerify, type RpsMove } from '../games.ts';
import { again } from './rounds.ts';
import type { Game, GameMsg, GameSession } from './session.ts';

export function rpsPick(s: GameSession, move: RpsMove) {
  const g = s.game;
  if (!g || g.kind !== 'rps' || g.phase !== 'play' || g.round !== 'on' || g.pick) return;
  const me = s.io.me();
  const salt = randomHex();
  const c = rpsCommit(move, salt);
  s.set({ pick: move, salt, commits: { ...g.commits, [me]: c } });
  s.io.send(s.others(g), { id: g.id, op: 'commit', c });
  maybeReveal(s);
}

/** Moves are only shown once everyone has committed, so nobody can change theirs after seeing another. */
function maybeReveal(s: GameSession) {
  const g = s.game;
  if (!g || !g.pick || !g.salt || g.round !== 'on') return;
  const me = s.io.me();
  if (g.reveals[me] || !g.players.every((k) => g.commits[k])) return;
  s.set({ reveals: { ...g.reveals, [me]: g.pick } });
  s.io.send(s.others(g), { id: g.id, op: 'reveal', move: g.pick, salt: g.salt });
  maybeFinish(s);
}

export function rpsOn(s: GameSession, g: Game, from: string, m: GameMsg) {
  if (m.op === 'again') return again(s, g);
  if (g.round !== 'on') return;
  if (m.op === 'commit') {
    // A commitment can't be replaced once made.
    if (g.commits[from] || typeof m.c !== 'string' || !/^[0-9a-f]{64}$/.test(m.c)) return;
    s.set({ commits: { ...g.commits, [from]: m.c } });
    maybeReveal(s);
  } else if (m.op === 'reveal') {
    const commit = g.commits[from];
    // No reveal counts before I have committed too, or without a commitment to check it against.
    if (!commit || !g.commits[s.io.me()] || g.reveals[from]) return;
    if (!isRpsMove(m.move) || !rpsVerify(commit, m.move, m.salt)) {
      s.clearTimers();
      s.set({
        phase: 'over',
        note: `${s.io.name(from)} changed their move after picking. The game was stopped.`,
      });
      return;
    }
    s.set({ reveals: { ...g.reveals, [from]: m.move } });
    maybeFinish(s);
  }
}

function maybeFinish(s: GameSession) {
  const g = s.game;
  if (!g || g.round !== 'on' || !g.players.every((k) => g.reveals[k])) return;
  const [a, b] = g.players;
  const out = rpsOutcome(g.reveals[a], g.reveals[b]);
  const winner = out === 0 ? 'draw' : out === 1 ? a : b;
  s.set({
    round: 'done',
    winner,
    scores: out === 0 ? g.scores : { ...g.scores, [winner]: (g.scores[winner] ?? 0) + 1 },
  });
}
