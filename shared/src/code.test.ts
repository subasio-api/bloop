import { describe, expect, it } from 'vitest';
import { WORDS, codeFromLocation, formatCode, newCode, parseCode, roomLink } from './index.ts';

describe('room codes', () => {
  it('has 256 unique words', () => {
    expect(WORDS).toHaveLength(256);
    expect(new Set(WORDS).size).toBe(256);
  });
  it('round-trips through format and parse', () => {
    for (let i = 0; i < 200; i++) {
      const c = newCode();
      expect(parseCode(formatCode(c))).toEqual(c);
    }
  });
  it('tolerates spacing and case', () => {
    expect(parseCode('  Tiger 42  Pixel ')).toEqual({ nameplate: '42', password: 'tiger-pixel' });
  });
  it('rejects unknown words and bad shapes', () => {
    expect(parseCode('tiger-42')).toBeNull();
    expect(parseCode('zzz-42-tiger')).toBeNull();
    expect(parseCode('tiger-abc-pixel')).toBeNull();
  });
  it('keeps the password out of the path', () => {
    const c = { nameplate: '7', password: 'tiger-pixel' };
    const link = roomLink('https://x.dev', c);
    expect(link).toBe('https://x.dev/r/7#tiger-pixel');
    const u = new URL(link);
    expect(u.pathname).not.toContain('tiger');
    expect(codeFromLocation(u.pathname, u.hash)).toEqual(c);
  });
});
