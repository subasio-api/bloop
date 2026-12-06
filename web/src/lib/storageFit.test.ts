import { describe, expect, it } from 'vitest';
import { definitelyTooBig } from './storageFit';

const GIB = 1024 ** 3;

describe('definitelyTooBig', () => {
  it('refuses a file larger than a precise estimate', () => {
    expect(definitelyTooBig(5 * GIB, 3.3 * GIB + 12345, GIB)).toBe(true);
  });
  it('accepts a file that fits', () => {
    expect(definitelyTooBig(GIB, 10 * GIB + 7, 0)).toBe(false);
  });
  it('does not trust a whole-GiB capped quota (Brave: 2 GiB cap, 2 GiB file)', () => {
    expect(definitelyTooBig(2 * GIB, 2 * GIB, 1821)).toBe(false);
  });
  it('accepts when the browser gives no estimate', () => {
    expect(definitelyTooBig(2 * GIB, 0, 0)).toBe(false);
  });
});
