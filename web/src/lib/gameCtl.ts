/**
 * Runs the minigames. One game at a time per device. Every message is sent through `io.send`, which the
 * mesh wires to the encrypted data channel: nothing here ever goes through the signaling server.
 */
import { patch, useBloop } from '../store.ts';
import {
  GAMES,
  cleanReaction,
  cleanStroke,
  emptyBoard,
  isGameKind,
  isRpsMove,
  MAX_STROKES,
  randomDelay,
  randomHex,
  reactCommit,
  reactVerify,
  reactWinner,
  rpsCommit,
  rpsOutcome,
  rpsVerify,
  tttMove,
  tttResult,
  type Board,
  type GameKind,
  type Mark,
  type Reaction,
  type RpsMove,
  type Stroke,
} from './games.ts';

/** How long the host waits for slow tappers once the room has glowed. */
const REACT_GRACE_MS = 5000;

export interface Game {
  id: string;
  kind: GameKind;
  /** Who started it. Plays X, and decides who is in and when a round starts. */
  host: string;
  /** Device keys in the game, host first. */
  players: string[];
  /** `invited`: someone asked me; `waiting`: asked and not started yet; `play`; `over`. */
  phase: 'invited' | 'waiting' | 'play' | 'over';
  /** Plain words shown when the game is over. */
  note?: string;
  /** Rounds won so far, by device key. */
  scores: Record<string, number>;
  /** Host only: who was asked and hasn't answered. */
  asked: string[];
  // Tic-tac-toe
  board: Board;
  turn: Mark;
  // Rock paper scissors
  pick?: RpsMove;
  salt?: string;
  commits: Record<string, string>;
  reveals: Record<string, RpsMove>;
  // Shared by rock paper scissors, tic-tac-toe and reaction race
  round: 'on' | 'done';
  /** Who won the round, `draw`, or nothing. */
  winner?: string | 'draw';
  // Reaction race
  stage: 'idle' | 'wait' | 'go' | 'done';
  commit?: string;
  times: Record<string, Reaction>;
  /** Host only. */
  delay?: number;
  hostSalt?: string;
  // Doodle
  strokes: Stroke[];
}

export type GameMsg = { id: string } & (
  | { op: 'invite'; kind: GameKind }
  | { op: 'accept' }
  | { op: 'decline' }
  | { op: 'roster'; players: string[] }
  | { op: 'end'; note?: string }
  | { op: 'move'; i: number }
  | { op: 'again' }
  | { op: 'commit'; c: string }
  | { op: 'reveal'; move: RpsMove; salt: string }
  | { op: 'ready'; c: string }
  | { op: 'go' }
  | { op: 'tap'; ms: Reaction }
  | { op: 'result'; delay: number; salt: string; times: Record<string, Reaction> }
  | { op: 'stroke'; s: Stroke }
  | { op: 'clear' }
);

export interface GameIO {
  me: () => string;
  /** Sends to these devices over the encrypted channel. */
  send: (keys: string[], m: GameMsg) => void;
  /** Devices we are connected to right now. */
  connected: () => string[];
  /** Plain name of a device, for messages. */
  name: (key: string) => string;
}

const blank = (id: string, kind: GameKind, host: string, phase: Game['phase']): Game => ({
  id,
  kind,
  host,
  players: [host],
  phase,
  scores: {},
  asked: [],
  board: emptyBoard(),
  turn: 'X',
  commits: {},
  reveals: {},
  round: 'on',
  stage: 'idle',
  times: {},
  strokes: [],
});

export class GameCtl {
  private timers: number[] = [];
  /** Where the room glowed, for timing taps. */
  private goAt = 0;

  constructor(private io: GameIO) {}

  get game(): Game | undefined {
    return useBloop.getState().game;
  }

  private set(change: Partial<Game> | ((g: Game) => Partial<Game>)) {
    patch((s) => {
      if (!s.game) return {};
      return { game: { ...s.game, ...(typeof change === 'function' ? change(s.game) : change) } };
    });
  }

  private others(g: Game) {
    return g.players.filter((k) => k !== this.io.me());
  }

  private clearTimers() {
    for (const t of this.timers) clearTimeout(t);
    this.timers = [];
  }

  private busy() {
    const g = this.game;
    return !!g && g.phase !== 'over';
  }

  // ---- starting and stopping ----

  /** Ask these devices to play. */
  challenge(kind: GameKind, keys: string[]) {
    const me = this.io.me();
    const asked = [...new Set(keys)].filter((k) => k !== me && this.io.connected().includes(k));
    if (this.busy() || !asked.length) return;
    const id = crypto.randomUUID();
    // A doodle board is usable straight away; the others wait for their opponents.
    patch({ game: { ...blank(id, kind, me, GAMES[kind].min <= 1 ? 'play' : 'waiting'), asked } });
    this.io.send(asked, { id, op: 'invite', kind });
  }

  /** Whoever was asked says yes. */
  accept() {
    const g = this.game;
    if (!g || g.phase !== 'invited') return;
    this.set({ phase: 'waiting' });
    this.io.send([g.host], { id: g.id, op: 'accept' });
  }

  decline() {
    const g = this.game;
    if (!g || g.phase !== 'invited') return;
    this.io.send([g.host], { id: g.id, op: 'decline' });
    patch({ game: undefined });
  }

  /** Leave or close the game. The others are told, and the game ends cleanly for them. */
  leave() {
    const g = this.game;
    if (!g) return;
    this.clearTimers();
    if (g.phase !== 'over') {
      const targets = g.phase === 'invited' || (g.host !== this.io.me() && g.phase === 'waiting')
        ? [g.host]
        : this.others(g);
      this.io.send(targets, { id: g.id, op: 'end', note: `${this.io.name(this.io.me())} left the game.` });
    }
    patch({ game: undefined });
  }

  /** A device went away. If it was in my game, the game ends or carries on without it. */
  peerGone(key: string) {
    const g = this.game;
    if (!g || g.phase === 'over' || !g.players.includes(key)) return;
    this.dropPlayer(g, key, `${this.io.name(key)} left the game.`);
  }

  private dropPlayer(g: Game, key: string, note: string) {
    const two = !GAMES[g.kind].wholeRoom;
    const players = g.players.filter((k) => k !== key);
    if (two || key === g.host || players.length < GAMES[g.kind].min) {
      this.clearTimers();
      this.set({ phase: 'over', note, players });
      return;
    }
    this.set({ players, note });
    // The reaction race can finish without them.
    if (g.kind === 'react' && g.host === this.io.me() && g.stage !== 'done') this.reactMaybeFinish();
  }

  // ---- incoming ----

  onMsg(from: string, m: GameMsg) {
    if (!m || typeof m.id !== 'string' || typeof m.op !== 'string') return;
    const g = this.game;
    if (m.op === 'invite') {
      if (!isGameKind(m.kind)) return;
      if (this.busy()) {
        this.io.send([from], { id: m.id, op: 'decline' });
        return;
      }
      const game = blank(m.id, m.kind, from, 'invited');
      game.players = [from, this.io.me()];
      patch({ game });
      return;
    }
    if (!g || g.id !== m.id) return;
    const fromHost = from === g.host;
    const me = this.io.me();
    const isHost = g.host === me;

    switch (m.op) {
      case 'accept':
        if (isHost && g.asked.includes(from) && !g.players.includes(from)) this.hostAdd(g, from);
        break;
      case 'decline':
        if (isHost) this.declined(g, from);
        break;
      case 'roster': {
        if (!fromHost || !Array.isArray(m.players)) break;
        const players = m.players.filter((k): k is string => typeof k === 'string').slice(0, 8);
        if (!players.includes(me)) break;
        this.set({ players, phase: 'play' });
        break;
      }
      case 'end':
        if (isHost && g.asked.includes(from)) {
          this.declined(g, from);
          break;
        }
        if (!g.players.includes(from) && !fromHost) break;
        this.dropPlayer(g, from, typeof m.note === 'string' ? m.note.slice(0, 120) : `${this.io.name(from)} left the game.`);
        break;
      default:
        if (g.phase !== 'play' || !g.players.includes(from)) return;
        this.play(g, from, m);
    }
  }

  /** Host: someone asked said no (or left before answering). */
  private declined(g: Game, from: string) {
    if (!g.asked.includes(from)) return;
    const asked = g.asked.filter((k) => k !== from);
    this.set({ asked });
    if (!asked.length && g.players.length < GAMES[g.kind].min)
      this.set({ phase: 'over', note: 'Nobody wants to play right now.' });
  }

  private hostAdd(g: Game, key: string) {
    const players = [...g.players, key].slice(0, GAMES[g.kind].max);
    const asked = g.asked.filter((k) => k !== key);
    this.set({ players, asked, phase: players.length >= GAMES[g.kind].min ? 'play' : 'waiting' });
    this.io.send(players.filter((k) => k !== this.io.me()), { id: g.id, op: 'roster', players });
  }

  private play(g: Game, from: string, m: GameMsg) {
    switch (g.kind) {
      case 'ttt':
        return this.tttOn(g, from, m);
      case 'rps':
        return this.rpsOn(g, from, m);
      case 'react':
        return this.reactOn(g, from, m);
      case 'doodle':
        return this.doodleOn(g, from, m);
    }
  }

  // ---- tic-tac-toe ----

  private markOf(g: Game, key: string): Mark {
    return key === g.host ? 'X' : 'O';
  }

  tttPlay(i: number) {
    const g = this.game;
    if (!g || g.kind !== 'ttt' || g.phase !== 'play') return;
    if (this.tttApply(g, this.io.me(), i)) this.io.send(this.others(g), { id: g.id, op: 'move', i });
  }

  private tttApply(g: Game, from: string, i: unknown): boolean {
    const mark = this.markOf(g, from);
    const board = tttMove(g.board, g.turn, mark, i);
    if (!board) return false;
    const res = tttResult(board);
    const change: Partial<Game> = { board, turn: mark === 'X' ? 'O' : 'X' };
    if (res) {
      change.round = 'done';
      change.winner = res === 'draw' ? 'draw' : from;
      if (res !== 'draw') change.scores = { ...g.scores, [from]: (g.scores[from] ?? 0) + 1 };
    }
    this.set(change);
    return true;
  }

  private tttOn(g: Game, from: string, m: GameMsg) {
    if (m.op === 'move') this.tttApply(g, from, m.i);
    else if (m.op === 'again') this.again(g);
  }

  /** Start another round. Only counts when the last one is finished, so two taps never reset twice. */
  again(g = this.game) {
    if (!g || g.phase !== 'play' || g.round !== 'done') return;
    if (g.kind !== 'ttt' && g.kind !== 'rps') return;
    this.set({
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

  askAgain() {
    const g = this.game;
    if (!g || g.round !== 'done') return;
    this.io.send(this.others(g), { id: g.id, op: 'again' });
    this.again(g);
  }

  // ---- rock paper scissors ----

  rpsPick(move: RpsMove) {
    const g = this.game;
    if (!g || g.kind !== 'rps' || g.phase !== 'play' || g.round !== 'on' || g.pick) return;
    const me = this.io.me();
    const salt = randomHex();
    const c = rpsCommit(move, salt);
    this.set({ pick: move, salt, commits: { ...g.commits, [me]: c } });
    this.io.send(this.others(g), { id: g.id, op: 'commit', c });
    this.rpsMaybeReveal();
  }

  /** Moves are only shown once everyone has committed, so nobody can change theirs after seeing another. */
  private rpsMaybeReveal() {
    const g = this.game;
    if (!g || !g.pick || !g.salt || g.round !== 'on') return;
    const me = this.io.me();
    if (g.reveals[me] || !g.players.every((k) => g.commits[k])) return;
    this.set({ reveals: { ...g.reveals, [me]: g.pick } });
    this.io.send(this.others(g), { id: g.id, op: 'reveal', move: g.pick, salt: g.salt });
    this.rpsMaybeFinish();
  }

  private rpsOn(g: Game, from: string, m: GameMsg) {
    if (m.op === 'again') return this.again(g);
    if (g.round !== 'on') return;
    if (m.op === 'commit') {
      // A commitment can't be replaced once made.
      if (g.commits[from] || typeof m.c !== 'string' || !/^[0-9a-f]{64}$/.test(m.c)) return;
      this.set({ commits: { ...g.commits, [from]: m.c } });
      this.rpsMaybeReveal();
    } else if (m.op === 'reveal') {
      const commit = g.commits[from];
      // No reveal counts before I have committed too, or without a commitment to check it against.
      if (!commit || !g.commits[this.io.me()] || g.reveals[from]) return;
      if (!isRpsMove(m.move) || !rpsVerify(commit, m.move, m.salt)) {
        this.clearTimers();
        this.set({
          phase: 'over',
          note: `${this.io.name(from)} changed their move after picking. The game was stopped.`,
        });
        return;
      }
      this.set({ reveals: { ...g.reveals, [from]: m.move } });
      this.rpsMaybeFinish();
    }
  }

  private rpsMaybeFinish() {
    const g = this.game;
    if (!g || g.round !== 'on' || !g.players.every((k) => g.reveals[k])) return;
    const [a, b] = g.players;
    const out = rpsOutcome(g.reveals[a], g.reveals[b]);
    const winner = out === 0 ? 'draw' : out === 1 ? a : b;
    this.set({
      round: 'done',
      winner,
      scores: out === 0 ? g.scores : { ...g.scores, [winner]: (g.scores[winner] ?? 0) + 1 },
    });
  }

  // ---- reaction race ----

  /** Host: start a round. Everyone waits, the room glows after a secret random delay, then they tap. */
  reactStart() {
    const g = this.game;
    const me = this.io.me();
    if (!g || g.kind !== 'react' || g.phase !== 'play' || g.host !== me) return;
    if (g.stage === 'wait' || g.stage === 'go') return;
    const delay = randomDelay();
    const salt = randomHex();
    const c = reactCommit(delay, salt);
    this.clearTimers();
    this.set({ stage: 'wait', commit: c, times: {}, winner: undefined, delay, hostSalt: salt });
    this.io.send(this.others(g), { id: g.id, op: 'ready', c });
    this.timers.push(
      window.setTimeout(() => {
        const cur = this.game;
        if (!cur || cur.stage !== 'wait') return;
        this.goAt = performance.now();
        this.set({ stage: 'go' });
        this.io.send(this.others(cur), { id: cur.id, op: 'go' });
        this.timers.push(window.setTimeout(() => this.reactFinish(), REACT_GRACE_MS));
      }, delay),
    );
  }

  /** Tap: before the glow is a false start, after it is a time. */
  reactTap() {
    const g = this.game;
    const me = this.io.me();
    if (!g || g.kind !== 'react' || g.phase !== 'play' || g.times[me] !== undefined) return;
    let t: Reaction;
    if (g.stage === 'wait') t = 'early';
    else if (g.stage === 'go') t = Math.max(0, Math.round(performance.now() - this.goAt));
    else return;
    this.set({ times: { ...g.times, [me]: t } });
    if (g.host === me) this.reactMaybeFinish();
    else this.io.send([g.host], { id: g.id, op: 'tap', ms: t });
  }

  private reactOn(g: Game, from: string, m: GameMsg) {
    const isHost = g.host === this.io.me();
    if (m.op === 'ready' && from === g.host && !isHost) {
      if (typeof m.c !== 'string' || !/^[0-9a-f]{64}$/.test(m.c)) return;
      this.set({ stage: 'wait', commit: m.c, times: {}, winner: undefined });
    } else if (m.op === 'go' && from === g.host && !isHost && g.stage === 'wait') {
      this.goAt = performance.now();
      this.set({ stage: 'go' });
    } else if (m.op === 'tap' && isHost && (g.stage === 'wait' || g.stage === 'go')) {
      const t = cleanReaction(m.ms);
      if (t === undefined || g.times[from] !== undefined) return;
      this.set({ times: { ...g.times, [from]: t } });
      this.reactMaybeFinish();
    } else if (m.op === 'result' && from === g.host && !isHost) {
      if (!g.commit || !reactVerify(g.commit, m.delay, m.salt)) {
        this.set({ phase: 'over', note: `${this.io.name(from)} changed the wait after the round started. The game was stopped.` });
        return;
      }
      const times: Record<string, Reaction> = {};
      for (const k of g.players) {
        const t = cleanReaction(m.times?.[k]);
        if (t !== undefined) times[k] = t;
      }
      this.reactDone(g, times);
    }
  }

  private reactMaybeFinish() {
    const g = this.game;
    if (!g || g.stage === 'done' || g.stage === 'idle') return;
    if (g.players.every((k) => g.times[k] !== undefined)) this.reactFinish();
  }

  /** Host: reveal the delay and share everyone's times. */
  private reactFinish() {
    const g = this.game;
    if (!g || (g.stage !== 'wait' && g.stage !== 'go') || g.delay === undefined || !g.hostSalt) return;
    this.clearTimers();
    this.io.send(this.others(g), { id: g.id, op: 'result', delay: g.delay, salt: g.hostSalt, times: g.times });
    this.reactDone(g, g.times);
  }

  private reactDone(g: Game, times: Record<string, Reaction>) {
    const winner = reactWinner(times);
    this.set({
      stage: 'done',
      times,
      winner: winner ?? 'draw',
      scores: winner ? { ...g.scores, [winner]: (g.scores[winner] ?? 0) + 1 } : g.scores,
    });
  }

  // ---- doodle board ----

  doodleStroke(s: Stroke) {
    const g = this.game;
    if (!g || g.kind !== 'doodle' || g.phase !== 'play') return;
    this.addStroke(s);
    this.io.send(this.others(g), { id: g.id, op: 'stroke', s });
  }

  doodleClear() {
    const g = this.game;
    if (!g || g.kind !== 'doodle' || g.phase !== 'play') return;
    this.set({ strokes: [] });
    this.io.send(this.others(g), { id: g.id, op: 'clear' });
  }

  private addStroke(raw: unknown) {
    const s = cleanStroke(raw);
    if (!s) return;
    this.set((g) => ({ strokes: [...g.strokes, s].slice(-MAX_STROKES) }));
  }

  private doodleOn(_g: Game, _from: string, m: GameMsg) {
    if (m.op === 'stroke') this.addStroke(m.s);
    else if (m.op === 'clear') this.set({ strokes: [] });
  }
}
