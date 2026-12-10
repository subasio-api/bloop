import { afterEach, describe, expect, it, vi } from 'vitest';
import { formatSelfTest, runSteps, summary, type Step } from './steps.ts';

const step = (id: string, more: Partial<Step> = {}): Step => ({
  id,
  label: `Step ${id}`,
  timeoutMs: 1000,
  late: 'too slow',
  run: async () => 'fine',
  ...more,
});

afterEach(() => void vi.useRealTimers());

describe('the self-test', () => {
  it('reports a forced failure, skips what depended on it and carries on with the rest', async () => {
    const results = await runSteps(
      [
        step('a', {
          run: async () => {
            throw new Error('blocked by a test');
          },
        }),
        step('b', { needs: ['a'] }),
        step('c'),
        step('d', { skip: () => 'Switched off.' }),
      ],
      () => {},
    );
    expect(results.map((r) => r.status)).toEqual(['fail', 'skip', 'pass', 'skip']);
    expect(results[0].detail).toBe('blocked by a test');
    expect(results[1].detail).toBe('Needs “Step a” to work first.');
    expect(summary(results)).toBe('1 of 4 steps failed.');
    const report = formatSelfTest(results, { browser: 'Test' });
    expect(report).toContain('browser: Test');
    expect(report).toMatch(/FAIL {2}Step a \(\d\.\d s\): blocked by a test/);
    expect(report).toContain('SKIPPED  Step d: Switched off.');
  });

  it('joins the app’s network report onto the end of the report', async () => {
    const results = await runSteps([step('a')], () => {});
    const network = 'Network\nUDP out over IPv4: yes';
    const report = formatSelfTest(results, { browser: 'Test' }, network);
    expect(report.endsWith(`Every step passed.\n\n${network}`)).toBe(true);
    expect(formatSelfTest(results, { browser: 'Test' })).not.toContain('Network');
  });

  it('gives up on a step that hangs', async () => {
    vi.useFakeTimers();
    const done = runSteps([step('a', { run: () => new Promise(() => {}) })], () => {});
    await vi.advanceTimersByTimeAsync(1001);
    expect((await done)[0]).toMatchObject({ status: 'fail', detail: 'too slow' });
  });

  it('shows each step as it runs', async () => {
    const seen: string[] = [];
    const results = await runSteps([step('a')], (r) => seen.push(r[0].status));
    expect(seen).toEqual(['running', 'pass']);
    expect(summary(results)).toBe('Every step passed.');
  });
});
