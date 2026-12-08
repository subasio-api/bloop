/**
 * Runs the minigames. One game at a time per device. Every message is sent through `io.send`, which the
 * mesh wires to the encrypted data channel: nothing here ever goes through the signaling server.
 * Starting, joining and leaving live here; each game's rules are in `game/`.
 */
import { patch } from '../store.ts';
import { GAMES, emptyBoard, isGameKind, type GameKind, type RpsMove, type Stroke } from './games.ts';
import { doodleClear, doodleOn, doodleStroke } from './game/doodle.ts';
import { ReactionRace } from './game/react.ts';
import { askAgain } from './game/rounds.ts';
import { rpsOn, rpsPick } from './game/rps.ts';
import { GameSession, type Game, type GameIO, type GameMsg } from './game/session.ts';
import { tttOn, tttPlay } from './game/ttt.ts';

export type { Game, GameIO, GameMsg };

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
  private s: GameSession;
  private race: ReactionRace;

  constructor(private io: GameIO) {
    this.s = new GameSession(io);
    this.race = new ReactionRace(this.s);
  }

  get game(): Game | undefined {
    return this.s.game;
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
    this.s.set({ phase: 'waiting' });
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
    this.s.clearTimers();
    if (g.phase !== 'over') {
      const targets =
        g.phase === 'invited' || (g.host !== this.io.me() && g.phase === 'waiting')
          ? [g.host]
          : this.s.others(g);
      const note = `${this.io.name(this.io.me())} left the game.`;
      this.io.send(targets, { id: g.id, op: 'end', note });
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
      this.s.clearTimers();
      this.s.set({ phase: 'over', note, players });
      return;
    }
    this.s.set({ players, note });
    // The reaction race can finish without them.
    if (g.kind === 'react' && g.host === this.io.me() && g.stage !== 'done')
      this.race.maybeFinish();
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
        this.s.set({ players, phase: 'play' });
        break;
      }
      case 'end': {
        if (isHost && g.asked.includes(from)) {
          this.declined(g, from);
          break;
        }
        if (!g.players.includes(from) && !fromHost) break;
        const note =
          typeof m.note === 'string' ? m.note.slice(0, 120) : `${this.io.name(from)} left the game.`;
        this.dropPlayer(g, from, note);
        break;
      }
      default:
        if (g.phase !== 'play' || !g.players.includes(from)) return;
        this.play(g, from, m);
    }
  }

  /** Host: someone asked said no (or left before answering). */
  private declined(g: Game, from: string) {
    if (!g.asked.includes(from)) return;
    const asked = g.asked.filter((k) => k !== from);
    this.s.set({ asked });
    if (!asked.length && g.players.length < GAMES[g.kind].min)
      this.s.set({ phase: 'over', note: 'Nobody wants to play right now.' });
  }

  private hostAdd(g: Game, key: string) {
    const players = [...g.players, key].slice(0, GAMES[g.kind].max);
    const asked = g.asked.filter((k) => k !== key);
    this.s.set({ players, asked, phase: players.length >= GAMES[g.kind].min ? 'play' : 'waiting' });
    this.io.send(
      players.filter((k) => k !== this.io.me()),
      { id: g.id, op: 'roster', players },
    );
  }

  private play(g: Game, from: string, m: GameMsg) {
    switch (g.kind) {
      case 'ttt':
        return tttOn(this.s, g, from, m);
      case 'rps':
        return rpsOn(this.s, g, from, m);
      case 'react':
        return this.race.on(g, from, m);
      case 'doodle':
        return doodleOn(this.s, m);
    }
  }

  // ---- what the player does ----

  tttPlay(i: number) {
    tttPlay(this.s, i);
  }
  rpsPick(move: RpsMove) {
    rpsPick(this.s, move);
  }
  askAgain() {
    askAgain(this.s);
  }
  reactStart() {
    this.race.start();
  }
  reactTap() {
    this.race.tap();
  }
  doodleStroke(stroke: Stroke) {
    doodleStroke(this.s, stroke);
  }
  doodleClear() {
    doodleClear(this.s);
  }
}
