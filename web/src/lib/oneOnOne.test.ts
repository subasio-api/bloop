import { describe, expect, it } from 'vitest';
import { oneOnOneCode } from './oneOnOne.ts';

const secret = (n: number) => new Uint8Array(32).fill(n);
const A = 'aa'.repeat(32);
const B = 'bb'.repeat(32);
const C = 'cc'.repeat(32);

describe('oneOnOneCode', () => {
  it('is the same room on both sides', () => {
    expect(oneOnOneCode(secret(1), A, B)).toEqual(oneOnOneCode(secret(1), B, A));
  });

  it('differs for another secret or another pair', () => {
    const base = oneOnOneCode(secret(1), A, B);
    expect(oneOnOneCode(secret(2), A, B).password).not.toBe(base.password);
    expect(oneOnOneCode(secret(1), A, C).password).not.toBe(base.password);
  });

  it('has a four-digit number and a 256-bit password', () => {
    const c = oneOnOneCode(secret(3), A, B);
    expect(Number(c.nameplate)).toBeGreaterThanOrEqual(1000);
    expect(Number(c.nameplate)).toBeLessThan(10000);
    expect(c.password).toMatch(/^[0-9a-f]{64}$/);
  });

  it('refuses a 1-on-1 with yourself', () => {
    expect(() => oneOnOneCode(secret(1), A, A)).toThrow();
  });
});
