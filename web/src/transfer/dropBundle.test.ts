import { describe, expect, it } from 'vitest';
import { BundleAnswers, MAX_BUNDLE, bundleFields, bundleOf, newBundle } from './dropBundle.ts';

describe('Drop bundles (H2)', () => {
  it('are made only for two or more files, and go into every offer of the drop', () => {
    expect(newBundle(0)).toBeUndefined();
    expect(newBundle(1)).toBeUndefined();
    const b = newBundle(4, () => 'drop-1');
    expect(b).toEqual({ id: 'drop-1', count: 4 });
    expect(bundleFields(b)).toEqual({ bundleId: 'drop-1', count: 4 });
    expect(bundleFields(undefined)).toEqual({});
    expect(newBundle(2)!.id).not.toBe(newBundle(2)!.id);
  });

  it('are read from an offer only when it says so properly', () => {
    expect(bundleOf({ bundleId: 'd', count: 4 })).toEqual({ id: 'd', count: 4 });
    expect(bundleOf({})).toBeUndefined();
    expect(bundleOf({ bundleId: '', count: 4 })).toBeUndefined();
    expect(bundleOf({ bundleId: 'x'.repeat(65), count: 4 })).toBeUndefined();
    expect(bundleOf({ bundleId: 'd', count: 1 })).toBeUndefined();
    expect(bundleOf({ bundleId: 'd', count: 2.5 })).toBeUndefined();
    expect(bundleOf({ bundleId: 'd', count: MAX_BUNDLE + 1 })).toBeUndefined();
    expect(bundleOf({ bundleId: 'd' } as never)).toBeUndefined();
    expect(bundleOf({ bundleId: 7, count: 4 } as never)).toBeUndefined();
  });

  it('remember one answer per drop and per sending device, for the files still to come', () => {
    const answers = new BundleAnswers();
    const offer = { bundleId: 'd1', count: 4 };
    expect(answers.get('sam', offer)).toBeUndefined();
    answers.set('sam', 'd1', true);
    expect(answers.get('sam', offer)).toBe(true);
    expect(answers.get('bea', offer)).toBeUndefined();
    expect(answers.get('sam', { bundleId: 'd2', count: 4 })).toBeUndefined();
    expect(answers.get('sam', {})).toBeUndefined();
    answers.set('sam', 'd2', false);
    expect(answers.get('sam', { bundleId: 'd2', count: 2 })).toBe(false);
  });
});
