import { describe, expect, it } from 'vitest';
import { pauseLeft } from './spokenPause.ts';

describe('the spoken-join countdown', () => {
  it('counts down in minutes and seconds, rounding up so it never shows 0:00 while paused', () => {
    const until = 1_000_000;
    expect(pauseLeft(until, until - 600_000)).toBe('10:00');
    expect(pauseLeft(until, until - 247_000)).toBe('4:07');
    expect(pauseLeft(until, until - 61_000)).toBe('1:01');
    expect(pauseLeft(until, until - 59_001)).toBe('1:00');
    expect(pauseLeft(until, until - 1)).toBe('0:01');
  });

  it('says nothing when there is no pause or it is over', () => {
    expect(pauseLeft(undefined, 5)).toBeUndefined();
    expect(pauseLeft(1000, 1000)).toBeUndefined();
    expect(pauseLeft(1000, 2000)).toBeUndefined();
  });
});
