import { describe, expect, it } from 'vitest';
import { WINDOW_S, isOpen } from './presenceStatus.ts';

const NOW = 1_796_700_000;

describe('who has bloop open', () => {
  it('nobody heard from is offline', () => {
    expect(isOpen(undefined, NOW)).toBe(false);
  });

  it('a recent record is open', () => {
    expect(isOpen({ created: NOW - 5, published: NOW - 5 }, NOW)).toBe(true);
  });

  it('a goodbye is offline however new', () => {
    expect(isOpen({ created: NOW, published: 0 }, NOW)).toBe(false);
  });

  it('a record that has aged past the window is offline (a crash, no goodbye)', () => {
    expect(isOpen({ created: NOW - WINDOW_S, published: NOW - WINDOW_S }, NOW)).toBe(false);
    expect(isOpen({ created: NOW, published: NOW - WINDOW_S + 1 }, NOW)).toBe(true);
  });

  it('a record from far in the future (a wrong clock) is not trusted', () => {
    expect(isOpen({ created: NOW, published: NOW + 10_000 }, NOW)).toBe(false);
  });
});
