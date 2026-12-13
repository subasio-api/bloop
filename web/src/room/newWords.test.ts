import { beforeEach, describe, expect, it } from 'vitest';
import type { RoomCode } from '@bloop/shared';
import { useBloop } from '../store.ts';
import { takeNewWords } from './newWords.ts';

const code = (): RoomCode => ({ nameplate: '12', password: 'old-words' }) as unknown as RoomCode;

describe('new spoken words', () => {
  beforeEach(() => useBloop.setState({ warning: undefined, spokenPausedUntil: undefined }));

  it('after three wrong codes only the words change, with no pause', () => {
    takeNewWords(code(), 'new-words');
    const s = useBloop.getState();
    expect(s.code?.password).toBe('new-words');
    expect(s.warning).toContain('new words');
    expect(s.spokenPausedUntil).toBeUndefined();
  });

  it('after three changes in ten minutes the host is told until when spoken joins are paused', () => {
    const until = Date.now() + 9 * 60_000;
    takeNewWords(code(), 'newer-words', until);
    const s = useBloop.getState();
    expect(s.spokenPausedUntil).toBe(until);
    expect(s.warning).toContain('paused');
  });

  it('a later change without a pause clears the countdown', () => {
    takeNewWords(code(), 'a-b', Date.now() + 60_000);
    takeNewWords(code(), 'c-d');
    expect(useBloop.getState().spokenPausedUntil).toBeUndefined();
  });
});
