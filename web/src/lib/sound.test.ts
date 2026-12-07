import { describe, expect, it } from 'vitest';
import { GAP_MS, soundFor, throttle, type SoundEvent } from './sound.ts';
import { mentions } from './mention.ts';

describe('which bloop', () => {
  const all: SoundEvent[] = ['file', 'text', 'request', 'finished', 'chat', 'mention', 'join'];

  it('uses the main bloop for things sent and finished, the soft one for chat and joins', () => {
    expect(all.map((e) => soundFor(e, false))).toEqual([
      'bloop',
      'bloop',
      'bloop',
      'bloop',
      'bloop-soft',
      'bloop-soft',
      'bloop-soft',
    ]);
  });

  it('"only things sent to me" keeps files, text, requests and mentions', () => {
    expect(all.filter((e) => soundFor(e, true))).toEqual(['file', 'text', 'request', 'mention']);
  });
});

describe('throttle', () => {
  it('lets one through per 1.5 s, counted from the last one that played', () => {
    const may = throttle();
    expect(GAP_MS).toBe(1500);
    expect(may(0)).toBe(true);
    expect(may(100)).toBe(false);
    expect(may(1499)).toBe(false);
    // The blocked ones don't push the window along.
    expect(may(1500)).toBe(true);
    expect(may(2999)).toBe(false);
    expect(may(3000)).toBe(true);
  });
});

describe('mentions', () => {
  it('matches @name as a whole word, in any case', () => {
    expect(mentions('hey @Sam!', 'sam')).toBe(true);
    expect(mentions('@Windows PC are you there', 'Windows PC')).toBe(true);
    expect(mentions('@Sam (work), look', 'Sam (work)')).toBe(true);
  });
  it('ignores other names, plain names and addresses', () => {
    expect(mentions('hey @Samantha', 'Sam')).toBe(false);
    expect(mentions('hey Sam', 'Sam')).toBe(false);
    expect(mentions('mail me@sam', 'sam')).toBe(false);
    expect(mentions('@', '')).toBe(false);
  });
});
