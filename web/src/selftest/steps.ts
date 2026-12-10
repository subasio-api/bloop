/** Runs a list of checks one after another and words the result. Knows nothing about what they check. */
type Status = 'waiting' | 'running' | 'pass' | 'fail' | 'skip';

export interface Step {
  id: string;
  label: string;
  /** Steps that must have passed first. */
  needs?: string[];
  timeoutMs: number;
  /** What to say when it takes too long. */
  late: string;
  /** A reason not to run it at all. */
  skip?(): string | undefined;
  /** Resolves with a short note; throws with the reason it failed. */
  run(): Promise<string>;
}

export interface Result {
  id: string;
  label: string;
  status: Status;
  detail: string;
  ms?: number;
}

function within<T>(work: Promise<T>, ms: number, late: string): Promise<T> {
  let timer: ReturnType<typeof setTimeout>;
  const limit = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error(late)), ms);
  });
  return Promise.race([work, limit]).finally(() => clearTimeout(timer));
}

export async function runSteps(
  steps: Step[],
  onChange: (results: Result[]) => void,
): Promise<Result[]> {
  const results: Result[] = steps.map(({ id, label }) => ({
    id,
    label,
    status: 'waiting',
    detail: '',
  }));
  const set = (i: number, change: Partial<Result>) => {
    results[i] = { ...results[i], ...change };
    onChange([...results]);
  };
  for (const [i, step] of steps.entries()) {
    const missing = results.find((r) => step.needs?.includes(r.id) && r.status !== 'pass');
    const why = missing ? `Needs “${missing.label}” to work first.` : step.skip?.();
    if (why) {
      set(i, { status: 'skip', detail: why });
      continue;
    }
    set(i, { status: 'running' });
    const from = Date.now();
    try {
      const detail = await within(step.run(), step.timeoutMs, step.late);
      set(i, { status: 'pass', detail, ms: Date.now() - from });
    } catch (e) {
      const detail = (e as Error)?.message || String(e);
      set(i, { status: 'fail', detail, ms: Date.now() - from });
    }
  }
  return results;
}

const WORD: Record<Status, string> = {
  waiting: 'NOT RUN',
  running: 'RUNNING',
  pass: 'PASS',
  fail: 'FAIL',
  skip: 'SKIPPED',
};

export function summary(results: Result[]): string {
  const failed = results.filter((r) => r.status === 'fail').length;
  if (failed) return `${failed} of ${results.length} steps failed.`;
  return results.some((r) => r.status === 'skip')
    ? 'Nothing failed, but some steps were skipped.'
    : 'Every step passed.';
}

/** Plain text for "Copy report". */
export function formatSelfTest(
  results: Result[],
  about: Record<string, string>,
  /** The app's connection test report (`platform/connectionTest.ts`), joined on at the end. */
  network?: string,
): string {
  return [
    'bloop self-test',
    ...Object.entries(about).map(([k, v]) => `${k}: ${v}`),
    '',
    ...results.map((r) => {
      const time = r.ms === undefined ? '' : ` (${(r.ms / 1000).toFixed(1)} s)`;
      return `${WORD[r.status]}  ${r.label}${time}: ${r.detail}`;
    }),
    '',
    summary(results),
    ...(network ? ['', network] : []),
  ].join('\n');
}
