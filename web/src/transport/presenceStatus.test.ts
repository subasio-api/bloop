import { describe, expect, it } from 'vitest';
import {
  WINDOW_S,
  isKnocking,
  isOpen,
  knockStarted,
  knockedFor,
  myKnock,
  onIncoming,
  onKnockChange,
  sawRecord,
  seen,
  setKnock,
} from './presenceStatus.ts';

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

  it('knocks for two reasons apart: ending one keeps the other, and the earliest time is said (H2)', () => {
    setKnock('cy', NOW, 'room');
    setKnock('cy', NOW - 50, 'queued');
    expect(myKnock('cy')).toBe(NOW - 50);
    expect(knockedFor()).toContain('cy');
    setKnock('cy', undefined, 'room'); // left the 1-on-1: the queued files still knock
    expect(myKnock('cy')).toBe(NOW - 50);
    setKnock('cy', NOW, 'room');
    setKnock('cy', undefined, 'queued'); // the files went: still waiting in the 1-on-1
    expect(myKnock('cy')).toBe(NOW);
    setKnock('cy', undefined, 'room');
    expect(myKnock('cy')).toBeUndefined();
    expect(knockedFor()).not.toContain('cy');
  });
});

describe('incoming knocks (H2)', () => {
  const open = (knock?: number) => ({ created: NOW, published: NOW, ...(knock === undefined ? {} : { knock }) });

  it('start when an open record first knocks, or knocks anew; not again for the same knock', () => {
    expect(knockStarted(undefined, open(NOW - 5), NOW)).toBe(true);
    expect(knockStarted(open(), open(NOW - 5), NOW)).toBe(true);
    expect(knockStarted(open(NOW - 5), { ...open(NOW - 5), created: NOW + 1 }, NOW)).toBe(false);
    expect(knockStarted(open(NOW - 5), open(NOW - 1), NOW)).toBe(true);
    expect(knockStarted(open(NOW - 5), open(), NOW)).toBe(false);
    // A goodbye or a stale record never knocks.
    expect(knockStarted(undefined, { created: NOW, published: 0, knock: NOW }, NOW)).toBe(false);
    expect(knockStarted(undefined, { created: NOW, published: NOW - WINDOW_S - 1, knock: NOW }, NOW)).toBe(false);
  });

  it('tell their listeners once per knock as records come in', () => {
    const heard: string[] = [];
    const stop = onIncoming((key) => heard.push(key));
    sawRecord('dee', open(), NOW);
    sawRecord('dee', open(NOW - 3), NOW);
    sawRecord('dee', { ...open(NOW - 3), created: NOW + 1 }, NOW);
    sawRecord('dee', open(), NOW);
    sawRecord('dee', open(NOW), NOW);
    stop();
    sawRecord('dee', open(NOW - 9), NOW);
    expect(heard).toEqual(['dee', 'dee']);
    expect(isKnocking('dee', NOW * 1000)).toBe(true);
    seen.delete('dee');
  });
});
