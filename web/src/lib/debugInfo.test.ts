import { expect, test } from 'vitest';
import { debugText, detailOf } from './debugInfo.ts';

test('detailOf keeps the raw error and the step, and no contents', () => {
  const d = detailOf(new DOMException('gone', 'NotFoundError'), 'hash', {
    size: 5,
    type: 'application/pdf',
  });
  expect(d).toEqual({
    step: 'hash',
    errorName: 'NotFoundError',
    errorMessage: 'gone',
    size: 5,
    type: 'application/pdf',
  });
});

test('debugText names the step, error, size and type', () => {
  const t = debugText(detailOf(new Error('boom'), 'write', { size: 9, type: '' }), {
    ua: 'UA',
    platform: 'P',
  });
  expect(t).toContain('step: write');
  expect(t).toContain('error: Error: boom');
  expect(t).toContain('size: 9');
  expect(t).toContain('type: unknown');
});

test('non-Error throws are described', () => {
  expect(detailOf('weird', 'save').errorMessage).toBe('weird');
});
