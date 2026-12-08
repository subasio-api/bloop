import { useEffect, useRef, useState } from 'react';
import { Check, Loader, Minus, Play, X } from 'lucide-react';
import { useBloop } from '../store.ts';
import { browserInfo, deviceKind } from '../platform/device.ts';
import { formatSelfTest, runSteps, summary, type Result } from '../selftest/steps.ts';
import { CopyButton } from './CopyButton.tsx';

const ICONS = { waiting: Minus, running: Loader, pass: Check, fail: X, skip: Minus };
const WORDS = {
  waiting: 'Waiting',
  running: 'Testing…',
  pass: 'Pass',
  fail: 'Fail',
  skip: 'Skipped',
};

/** One tap, a pass or fail for every step, and a report to paste to whoever is helping. */
export function SelfTest() {
  const [results, setResults] = useState<Result[]>([]);
  const [running, setRunning] = useState(false);
  const stop = useRef<() => void>(undefined);
  useEffect(() => () => stop.current?.(), []);

  const run = async () => {
    setRunning(true);
    setResults([]);
    try {
      // Fetched only when asked for.
      const { selfTest } = await import('../selftest/loopback.ts');
      const test = selfTest({ directOnly: useBloop.getState().directOnly });
      stop.current = test.close;
      await runSteps(test.steps, setResults).finally(test.close);
    } catch {
      setResults([
        {
          id: 'load',
          label: 'Start the test',
          status: 'fail',
          detail: 'The test couldn’t be loaded. Check your connection and try again.',
        },
      ]);
    }
    setRunning(false);
  };

  const report = () =>
    formatSelfTest(results, {
      version: __APP_VERSION__,
      when: new Date().toISOString(),
      device: deviceKind(),
      browser: browserInfo().ua,
      page: location.origin,
    });

  return (
    <section aria-label="Full self-test" className="flex flex-col gap-2">
      <p className="text-muted">
        Sends a 5 MB test file from this device to itself, through bloop’s server and then directly.
        Nothing of yours is used.
      </p>
      <button className="btn btn-quiet self-start" disabled={running} onClick={() => void run()}>
        <Play size={16} /> Run a full self-test
      </button>
      {results.length > 0 && (
        <ul className="flex flex-col gap-2">
          {results.map((r) => {
            const Icon = ICONS[r.status];
            return (
              <li
                key={r.id}
                data-testid={`selftest-${r.id}`}
                data-status={r.status}
                className="flex items-start gap-3 rounded-xl border border-line p-3"
              >
                <Icon size={18} aria-hidden className="mt-0.5 shrink-0" />
                <span className="min-w-0">
                  <span className="font-bold">
                    {r.label}: {WORDS[r.status]}
                  </span>
                  <span className="block text-muted">{r.detail}</span>
                </span>
              </li>
            );
          })}
        </ul>
      )}
      <p role="status" data-testid="selftest-summary" className="font-bold">
        {running ? 'Running the self-test…' : results.length > 0 && summary(results)}
      </p>
      {!running && results.length > 0 && <CopyButton text={report} label="Copy report" />}
    </section>
  );
}
