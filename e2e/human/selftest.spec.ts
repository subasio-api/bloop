// P3: the full self-test in the owner's two browsers, with their own default settings.
import { expect, test } from '@playwright/test';
import { person, startDev, type BrowserName, type DevServer, type Person } from './harness.ts';
import * as ui from './steps.ts';

/** The same privacy setting as failures.spec.ts: it stops direct links, so one step has to fail. */
const NO_UDP = { webrtc: { ip_handling_policy: 'disable_non_proxied_udp' } };
const STEPS = ['server', 'key', 'storage', 'relay', 'direct', 'direct-file', 'sound'];

let server: DevServer;
const people: Person[] = [];
test.beforeAll(async () => {
  server = await startDev('dev');
});
test.afterAll(() => server?.stop());
test.afterEach(async () => {
  await Promise.all(people.splice(0).map((p) => p.close()));
});

async function selfTest(browser: BrowserName, preferences?: object) {
  const p = await person(browser, 'Sam', preferences);
  people.push(p);
  await ui.visit(p, server.url);
  await ui.onboard(p);
  await p.context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await p.page.getByTestId('settings').click();
  await p.page.getByRole('button', { name: 'Open connection test' }).click();
  await p.page.getByRole('button', { name: 'Run a full self-test' }).click();
  const summary = p.page.getByTestId('selftest-summary');
  await expect(summary).not.toHaveText(/Running/, { timeout: 60_000 });
  await p.page.getByRole('button', { name: 'Copy report' }).click();
  const report = await p.page.evaluate(() => navigator.clipboard.readText());
  console.log(report);
  const statuses = await Promise.all(
    STEPS.map((id) => p.page.getByTestId(`selftest-${id}`).getAttribute('data-status')),
  );
  return { report, statuses: Object.fromEntries(STEPS.map((id, i) => [id, statuses[i]])) };
}

const ALL_PASS = Object.fromEntries(STEPS.map((id) => [id, 'pass']));

for (const browser of ['edge', 'brave'] as const)
  test(`the self-test passes in ${browser}`, async () => {
    const { statuses, report } = await selfTest(browser);
    expect(statuses).toEqual(ALL_PASS);
    expect(report).toContain('Every step passed.');
  });

test('a browser that cannot connect directly is told exactly which step fails', async () => {
  const { statuses, report } = await selfTest('edge', NO_UDP);
  expect(statuses).toEqual({ ...ALL_PASS, direct: 'fail', 'direct-file': 'skip' });
  expect(report).toContain('FAIL  Open a direct link');
  expect(report).toContain('1 of 7 steps failed.');
});
