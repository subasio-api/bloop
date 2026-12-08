/** Reaction race: the host commits to a secret wait, the room glows, and the fastest tap wins. */
import {
  cleanReaction,
  randomDelay,
  randomHex,
  reactCommit,
  reactVerify,
  reactWinner,
  type Reaction,
} from '../games.ts';
import type { Game, GameMsg, GameSession } from './session.ts';

/** How long the host waits for slow tappers once the room has glowed. */
const REACT_GRACE_MS = 5000;

export class ReactionRace {
  /** Where the room glowed, for timing taps. */
  private goAt = 0;

  constructor(private s: GameSession) {}

  /** Host: start a round. Everyone waits, the room glows after a secret random delay, then they tap. */
  start() {
    const s = this.s;
    const g = s.game;
    const me = s.io.me();
    if (!g || g.kind !== 'react' || g.phase !== 'play' || g.host !== me) return;
    if (g.stage === 'wait' || g.stage === 'go') return;
    const delay = randomDelay();
    const salt = randomHex();
    const c = reactCommit(delay, salt);
    s.clearTimers();
    s.set({ stage: 'wait', commit: c, times: {}, winner: undefined, delay, hostSalt: salt });
    s.io.send(s.others(g), { id: g.id, op: 'ready', c });
    s.later(() => {
      const cur = s.game;
      if (!cur || cur.stage !== 'wait') return;
      this.goAt = performance.now();
      s.set({ stage: 'go' });
      s.io.send(s.others(cur), { id: cur.id, op: 'go' });
      s.later(() => this.finish(), REACT_GRACE_MS);
    }, delay);
  }

  /** Tap: before the glow is a false start, after it is a time. */
  tap() {
    const s = this.s;
    const g = s.game;
    const me = s.io.me();
    if (!g || g.kind !== 'react' || g.phase !== 'play' || g.times[me] !== undefined) return;
    let t: Reaction;
    if (g.stage === 'wait') t = 'early';
    else if (g.stage === 'go') t = Math.max(0, Math.round(performance.now() - this.goAt));
    else return;
    s.set({ times: { ...g.times, [me]: t } });
    if (g.host === me) this.maybeFinish();
    else s.io.send([g.host], { id: g.id, op: 'tap', ms: t });
  }

  on(g: Game, from: string, m: GameMsg) {
    const s = this.s;
    const isHost = g.host === s.io.me();
    if (m.op === 'ready' && from === g.host && !isHost) {
      if (typeof m.c !== 'string' || !/^[0-9a-f]{64}$/.test(m.c)) return;
      s.set({ stage: 'wait', commit: m.c, times: {}, winner: undefined });
    } else if (m.op === 'go' && from === g.host && !isHost && g.stage === 'wait') {
      this.goAt = performance.now();
      s.set({ stage: 'go' });
    } else if (m.op === 'tap' && isHost && (g.stage === 'wait' || g.stage === 'go')) {
      const t = cleanReaction(m.ms);
      if (t === undefined || g.times[from] !== undefined) return;
      s.set({ times: { ...g.times, [from]: t } });
      this.maybeFinish();
    } else if (m.op === 'result' && from === g.host && !isHost) {
      if (!g.commit || !reactVerify(g.commit, m.delay, m.salt)) {
        s.set({
          phase: 'over',
          note: `${s.io.name(from)} changed the wait after the round started. The game was stopped.`,
        });
        return;
      }
      const times: Record<string, Reaction> = {};
      for (const k of g.players) {
        const t = cleanReaction(m.times?.[k]);
        if (t !== undefined) times[k] = t;
      }
      this.done(g, times);
    }
  }

  maybeFinish() {
    const g = this.s.game;
    if (!g || g.stage === 'done' || g.stage === 'idle') return;
    if (g.players.every((k) => g.times[k] !== undefined)) this.finish();
  }

  /** Host: reveal the delay and share everyone's times. */
  private finish() {
    const s = this.s;
    const g = s.game;
    if (!g || (g.stage !== 'wait' && g.stage !== 'go') || g.delay === undefined || !g.hostSalt)
      return;
    s.clearTimers();
    s.io.send(s.others(g), {
      id: g.id,
      op: 'result',
      delay: g.delay,
      salt: g.hostSalt,
      times: g.times,
    });
    this.done(g, g.times);
  }

  private done(g: Game, times: Record<string, Reaction>) {
    const winner = reactWinner(times);
    this.s.set({
      stage: 'done',
      times,
      winner: winner ?? 'draw',
      scores: winner ? { ...g.scores, [winner]: (g.scores[winner] ?? 0) + 1 } : g.scores,
    });
  }
}
