import { describe, expect, it } from 'vitest';
import { failureText, reasonFor, sayReason } from './transferErrors.ts';

describe('transfer error wording', () => {
  it('maps browser errors to a plain reason', () => {
    expect(reasonFor(new DOMException('x', 'QuotaExceededError'))).toBe('storage');
    expect(reasonFor(new Error('The quota has been exceeded'))).toBe('storage');
    expect(reasonFor(new DOMException('x', 'NotFoundError'))).toBe('read');
    expect(reasonFor(new Error('weird'))).toBe('other');
  });

  it('words the same failure for each side', () => {
    expect(sayReason('storage', 'send')).toContain('other device');
    expect(sayReason('storage', 'receive')).toContain('this device');
  });

  it('builds the "Couldn’t send X: reason. Try again" sentence', () => {
    expect(failureText('send', 'report.pdf', sayReason('storage', 'send'))).toBe(
      'Couldn’t send report.pdf: the other device is out of storage space. Try again',
    );
    // A reason that already ends in a full stop doesn't double up.
    expect(failureText('save', 'a.pdf', 'it didn’t work.')).toBe(
      'Couldn’t save a.pdf: it didn’t work. Try again',
    );
  });
});
