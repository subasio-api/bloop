/** What every minigame shares: the state of the one game in play, and the way to the other players. */
import { patch, useBloop } from '../../store.ts';
import type { GameKind, Board, Mark, Reaction, RpsMove, Stroke } from '../games.ts';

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

export class GameSession {
  private timers: number[] = [];

  constructor(readonly io: GameIO) {}

  get game(): Game | undefined {
    return useBloop.getState().game;
  }

  set(change: Partial<Game> | ((g: Game) => Partial<Game>)) {
    patch((s) => {
      if (!s.game) return {};
      return { game: { ...s.game, ...(typeof change === 'function' ? change(s.game) : change) } };
    });
  }

  /** The players other than this device. */
  others(g: Game) {
    return g.players.filter((k) => k !== this.io.me());
  }

  /** A timer that dies with the game. */
  later(fn: () => void, ms: number) {
    this.timers.push(window.setTimeout(fn, ms));
  }

  clearTimers() {
    for (const t of this.timers) clearTimeout(t);
    this.timers = [];
  }
}
