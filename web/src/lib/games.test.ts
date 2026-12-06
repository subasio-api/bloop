import { describe, expect, it } from 'vitest';
import {
  cleanReaction,
  cleanStroke,
  emptyBoard,
  reactCommit,
  reactVerify,
  reactWinner,
  rpsCommit,
  rpsOutcome,
  rpsVerify,
  tttMove,
  tttResult,
  randomDelay,
  REACT_MAX_DELAY,
  REACT_MIN_DELAY,
  type Board,
} from './games.ts';

const play = (moves: number[]): Board => {
  let b = emptyBoard();
  let turn: 'X' | 'O' = 'X';
  for (const m of moves) {
    const n = tttMove(b, turn, turn, m);
    if (!n) throw new Error(`illegal move ${m}`);
    b = n;
    turn = turn === 'X' ? 'O' : 'X';
  }
  return b;
};

describe('tic-tac-toe', () => {
  it('finds every winning line', () => {
    expect(tttResult(play([0, 3, 1, 4, 2]))).toEqual({ mark: 'X', line: [0, 1, 2] });
    expect(tttResult(play([0, 2, 1, 4, 8, 6]))).toEqual({ mark: 'O', line: [2, 4, 6] });
    expect(tttResult(play([0, 1, 4, 2, 8]))).toEqual({ mark: 'X', line: [0, 4, 8] });
    expect(tttResult(play([0, 1, 3, 2, 6]))).toEqual({ mark: 'X', line: [0, 3, 6] });
  });
  it('calls a full board with no line a draw', () => {
    expect(tttResult(play([0, 1, 2, 4, 3, 5, 7, 6, 8]))).toBe('draw');
  });
  it('is undecided mid-game', () => {
    expect(tttResult(play([0, 4]))).toBeUndefined();
  });
  it('refuses wrong turns, taken cells, bad cells and moves after the end', () => {
    const b = play([0]);
    expect(tttMove(b, 'O', 'X', 1)).toBeUndefined(); // not X's turn
    expect(tttMove(b, 'O', 'O', 0)).toBeUndefined(); // taken
    expect(tttMove(b, 'O', 'O', 9)).toBeUndefined();
    expect(tttMove(b, 'O', 'O', -1)).toBeUndefined();
    expect(tttMove(b, 'O', 'O', 1.5)).toBeUndefined();
    expect(tttMove(b, 'O', 'O', '1')).toBeUndefined();
    const won = play([0, 3, 1, 4, 2]);
    expect(tttMove(won, 'O', 'O', 8)).toBeUndefined();
  });
});

describe('rock paper scissors', () => {
  it('scores every pairing', () => {
    expect(rpsOutcome('rock', 'scissors')).toBe(1);
    expect(rpsOutcome('scissors', 'paper')).toBe(1);
    expect(rpsOutcome('paper', 'rock')).toBe(1);
    expect(rpsOutcome('scissors', 'rock')).toBe(-1);
    expect(rpsOutcome('rock', 'rock')).toBe(0);
  });
  it('accepts the move that was committed to', () => {
    const c = rpsCommit('rock', 'abc123');
    expect(c).toMatch(/^[0-9a-f]{64}$/);
    expect(rpsVerify(c, 'rock', 'abc123')).toBe(true);
  });
  it('rejects a changed move, a changed salt and junk', () => {
    const c = rpsCommit('rock', 'abc123');
    expect(rpsVerify(c, 'paper', 'abc123')).toBe(false);
    expect(rpsVerify(c, 'rock', 'abc124')).toBe(false);
    expect(rpsVerify(c, 'lizard', 'abc123')).toBe(false);
    expect(rpsVerify(c, 'rock', 5)).toBe(false);
  });
  it('does not show the move in the commitment', () => {
    for (const m of ['rock', 'paper', 'scissors'] as const)
      expect(rpsCommit(m, 's')).not.toContain(m);
    expect(rpsCommit('rock', 'a')).not.toBe(rpsCommit('rock', 'b'));
  });
});

describe('reaction race', () => {
  it('the fastest tap wins and false starts lose', () => {
    expect(reactWinner({ a: 300, b: 250, c: 'early' })).toBe('b');
    expect(reactWinner({ a: 'early', b: 'early' })).toBeUndefined();
    expect(reactWinner({})).toBeUndefined();
  });
  it('the host cannot change the delay it committed to', () => {
    const c = reactCommit(2500, 'salt');
    expect(reactVerify(c, 2500, 'salt')).toBe(true);
    expect(reactVerify(c, 2400, 'salt')).toBe(false);
    expect(reactVerify(c, 2500, 'other')).toBe(false);
    expect(reactVerify(c, '2500', 'salt')).toBe(false);
  });
  it('picks delays inside the range', () => {
    for (let i = 0; i < 50; i++) {
      const d = randomDelay();
      expect(d).toBeGreaterThanOrEqual(REACT_MIN_DELAY);
      expect(d).toBeLessThanOrEqual(REACT_MAX_DELAY);
    }
  });
  it('cleans reactions from the network', () => {
    expect(cleanReaction('early')).toBe('early');
    expect(cleanReaction(231.6)).toBe(232);
    expect(cleanReaction(-5)).toBe(0);
    expect(cleanReaction(1e9)).toBe(60_000);
    expect(cleanReaction('fast')).toBeUndefined();
    expect(cleanReaction(NaN)).toBeUndefined();
  });
});

describe('doodle strokes', () => {
  it('keeps good strokes and clamps the rest', () => {
    const s = cleanStroke({ id: 'x', c: '#e5484d', w: 0.01, p: [[0.1, 0.2], [2, -1]] })!;
    expect(s.p).toEqual([[0.1, 0.2], [1, 0]]);
    expect(s.c).toBe('#e5484d');
  });
  it('falls back for unknown colours and rejects junk', () => {
    expect(cleanStroke({ id: 'x', c: 'url(evil)', w: 9, p: [[0, 0]] })).toMatchObject({ c: '#1b1b1f', w: 0.1 });
    expect(cleanStroke(null)).toBeUndefined();
    expect(cleanStroke({ id: 'x', p: [] })).toBeUndefined();
    expect(cleanStroke({ id: 'x', p: [['a', 'b']] })).toBeUndefined();
    expect(cleanStroke({ p: [[0, 0]] })).toBeUndefined();
  });
  it('caps the number of points', () => {
    const p = Array.from({ length: 5000 }, () => [0.5, 0.5]);
    expect(cleanStroke({ id: 'x', c: 'erase', w: 0.01, p })!.p.length).toBe(1500);
  });
});
