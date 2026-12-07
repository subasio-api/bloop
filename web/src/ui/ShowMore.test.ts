import { describe, expect, it } from 'vitest';
import { isLong } from './ShowMore.tsx';

describe('isLong', () => {
  it('folds by characters and by lines', () => {
    expect(isLong('short')).toBe(false);
    expect(isLong('x'.repeat(500))).toBe(false);
    expect(isLong('x'.repeat(501))).toBe(true);
    expect(isLong('1\n2\n3\n4\n5\n6')).toBe(false);
    expect(isLong('1\n2\n3\n4\n5\n6\n7')).toBe(true);
  });
});
