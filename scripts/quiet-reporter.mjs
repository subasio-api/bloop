// A Playwright reporter that prints only what failed, then a one-line count.
const ANSI = new RegExp(String.fromCharCode(27) + '\\[[0-9;]*m', 'g');
const short = (error) =>
  (error?.message ?? String(error?.value ?? 'no error message'))
    .replace(ANSI, '')
    .split('\n')
    .slice(0, 12)
    .join('\n    ');

export default class QuietReporter {
  onBegin(_config, suite) {
    this.suite = suite;
  }

  onError(error) {
    console.log(`ERROR ${short(error)}`);
  }

  onEnd(result) {
    const count = { passed: 0, failed: 0, flaky: 0, skipped: 0, 'did not run': 0 };
    for (const test of this.suite.allTests()) {
      const outcome = test.outcome();
      if (outcome === 'expected') count.passed++;
      else if (outcome === 'flaky') count.flaky++;
      else if (outcome === 'skipped') count[test.results.length ? 'skipped' : 'did not run']++;
      else {
        count.failed++;
        // titlePath is ['', project, file, ...describes, title].
        console.log(`FAIL ${test.titlePath().filter(Boolean).join(' > ')}`);
        console.log(`    ${short(test.results.at(-1)?.error)}`);
      }
    }
    const parts = Object.entries(count)
      .filter(([, n]) => n)
      .map(([name, n]) => `${n} ${name}`);
    console.log(`${result.status}: ${parts.join(', ') || 'no tests'}`);
  }

  printsToStdio() {
    return true;
  }
}
