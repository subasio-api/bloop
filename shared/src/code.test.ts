import { describe, expect, it } from 'vitest';
import { WORDS, codeFromLocation, formatCode, newCode, parseCode, roomLink } from './index.ts';

describe('room codes', () => {
  it('has 256 unique words', () => {
    expect(WORDS).toHaveLength(256);
    expect(new Set(WORDS).size).toBe(256);
  });
  it('round-trips the spoken part through format and parse (the secret is never spoken)', () => {
    for (let i = 0; i < 200; i++) {
      const c = newCode();
      expect(parseCode(formatCode(c))).toEqual({ nameplate: c.nameplate, password: c.password });
      expect(formatCode(c)).not.toContain(c.secret);
    }
  });
  it('gives every new room its own 128-bit secret', () => {
    const secrets = new Set(Array.from({ length: 100 }, () => newCode().secret));
    expect(secrets.size).toBe(100);
    for (const s of secrets) {
      expect(s).toMatch(/^[A-Za-z0-9_-]{22}$/);
      // 22 base64url characters: 16 bytes.
      expect(atob(s!.replace(/-/g, '+').replace(/_/g, '/') + '==')).toHaveLength(16);
    }
  });
  it('uses 1–99 for the number, and grows to 3 then 4 digits when asked', () => {
    for (let i = 0; i < 300; i++) {
      expect(Number(newCode().nameplate)).toBeGreaterThanOrEqual(1);
      expect(Number(newCode().nameplate)).toBeLessThanOrEqual(99);
      expect(newCode(1).nameplate).toMatch(/^[1-9]\d{2}$/);
      expect(newCode(2).nameplate).toMatch(/^[1-9]\d{3}$/);
      expect(newCode(5).nameplate).toMatch(/^[1-9]\d{3}$/);
    }
    // A grown code is still typed and parsed the same way.
    const c = newCode(2);
    expect(parseCode(formatCode(c))?.nameplate).toBe(c.nameplate);
  });
  it('tolerates spacing and case', () => {
    expect(parseCode('  Tiger 42  Pixel ')).toEqual({ nameplate: '42', password: 'tiger-pixel' });
  });
  it('rejects unknown words and bad shapes', () => {
    expect(parseCode('tiger-42')).toBeNull();
    expect(parseCode('zzz-42-tiger')).toBeNull();
    expect(parseCode('tiger-abc-pixel')).toBeNull();
  });
  it('keeps the words and the secret out of the path', () => {
    const c = { nameplate: '7', password: 'tiger-pixel', secret: 'AAECAwQFBgcICQoLDA0ODw' };
    const link = roomLink('https://x.dev', c);
    expect(link).toBe('https://x.dev/r/7#tiger-pixel.AAECAwQFBgcICQoLDA0ODw');
    const u = new URL(link);
    expect(u.pathname).not.toContain('tiger');
    expect(u.pathname).not.toContain(c.secret);
    expect(codeFromLocation(u.pathname, u.hash)).toEqual(c);
  });
  it('still reads a link without a secret, and refuses a damaged secret', () => {
    expect(codeFromLocation('/r/7', '#tiger-pixel')).toEqual({ nameplate: '7', password: 'tiger-pixel' });
    expect(codeFromLocation('/r/7', '#tiger-pixel.short')).toBeNull();
    expect(codeFromLocation('/r/7', '#tiger-pixel.AAECAwQFBgcICQoLDA0ODw.x')).toBeNull();
  });
});
