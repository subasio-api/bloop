import { describe, expect, it } from 'vitest';
import { WINDOW_S, isKnocking, isOpen, myKnock, onKnockChange, seen, setKnock } from './presenceStatus.ts';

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

describe('1-on-1 knocks', () => {
  it('a contact knocks only while their open record says so', () => {
    seen.set('bea', { created: NOW, published: NOW, knock: NOW - 30 });
    expect(isKnocking('bea', NOW * 1000)).toBe(true);
    expect(isKnocking('bea', (NOW + WINDOW_S + 1) * 1000)).toBe(false);
    seen.set('bea', { created: NOW + 1, published: NOW + 1 });
    expect(isKnocking('bea', NOW * 1000)).toBe(false);
    seen.set('bea', { created: NOW + 2, published: 0, knock: NOW });
    expect(isKnocking('bea', NOW * 1000)).toBe(false);
    seen.delete('bea');
  });

  it('this device says when it starts and stops waiting, once each', () => {
    const heard: (number | undefined)[] = [];
    const stop = onKnockChange(() => heard.push(myKnock('sam')));
    setKnock('sam', NOW);
    setKnock('sam', NOW);
    setKnock('sam', undefined);
    stop();
    setKnock('sam', NOW);
    expect(heard).toEqual([NOW, undefined]);
    setKnock('sam', undefined);
  });
});
