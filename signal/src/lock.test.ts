import { describe, expect, it } from 'vitest';
import { canLock, newHostToken } from './lock.ts';

describe('host lock token', () => {
  it('makes long, unique, url-safe tokens', () => {
    const a = newHostToken();
    expect(a).toMatch(/^[A-Za-z0-9_-]{22}$/);
    expect(newHostToken()).not.toBe(a);
  });
  it('accepts only the exact stored token', () => {
    const t = newHostToken();
    expect(canLock(t, t)).toBe(true);
    expect(canLock(t, newHostToken())).toBe(false);
    expect(canLock(t, t.slice(0, -1))).toBe(false);
    expect(canLock(t, t + 'x')).toBe(false);
  });
  it('refuses when there is no stored token or the offer is not a string', () => {
    expect(canLock(undefined, 'x')).toBe(false);
    expect(canLock('', '')).toBe(false);
    expect(canLock(null, null)).toBe(false);
    expect(canLock('abc', 123)).toBe(false);
    expect(canLock('abc', null)).toBe(false);
  });
});
