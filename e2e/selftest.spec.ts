// P3: Settings > Connection test > "Run a full self-test", the one tap the owner uses on the iPhone.
import { NO_WORKER } from './fixtures.ts';
// Runs in WebKit too, where there is no WebRTC: the relay and storage steps must still pass.
import { expect, test, type Browser, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

async function selfTestPage(browser: Browser, prepare?: (page: Page) => Promise<unknown>) {
  const ctx = await browser.newContext();
  open.push(ctx);
  const page = await ctx.newPage();
  // Keeps what "Copy report" writes, in every engine.
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'clipboard', {
      value: {
        writeText: async (t: string) => void ((window as { copied?: string }).copied = t),
      },
    });
  });
  await prepare?.(page);
  await page.goto('/');
  await page.getByTestId('settings').click();
  await page.getByRole('button', { name: 'Open connection test' }).click();
  await page.getByRole('button', { name: 'Run a full self-test' }).click();
  await expect(page.getByTestId('selftest-summary')).not.toHaveText(/Running/, { timeout: 90_000 });
  return page;
}

const step = (page: Page, id: string) => page.getByTestId(`selftest-${id}`);
const status = (page: Page, id: string, value: string) =>
  expect(step(page, id)).toHaveAttribute('data-status', value);

async function report(page: Page) {
  await page.getByRole('button', { name: 'Copy report' }).click();
  return page.evaluate(() => (window as { copied?: string }).copied ?? '');
}

// The self-test talks to the Worker's echo partner until item 71.
test.skip(NO_WORKER, 'the self-test needs the Worker (item 71)');

test('every connection step passes, and the report can be copied', async ({
  browser,
  browserName,
}) => {
  const page = await selfTestPage(browser);
  for (const id of ['server', 'key', 'storage', 'relay']) await status(page, id, 'pass');
  await expect(step(page, 'relay')).toContainText('5 MB arrived intact');
  if (browserName === 'webkit') {
    // No OPFS here, so the database store is the one in use.
    await expect(step(page, 'storage')).toContainText('database');
    // Playwright's WebKit on Windows has no WebRTC: said plainly, not hidden.
    await status(page, 'direct', 'fail');
    await expect(step(page, 'direct')).toContainText('bloop uses the relay');
    await status(page, 'direct-file', 'skip');
  } else {
    await status(page, 'direct', 'pass');
    await status(page, 'direct-file', 'pass');
  }
  const text = await report(page);
  expect(text).toContain('bloop self-test');
  expect(text).toContain('PASS  5 MB through the encrypted relay');
  console.log(text);
});

test('a direct link that is forced to fail is reported as that step', async ({ browser }) => {
  const page = await selfTestPage(browser, (p) =>
    p.addInitScript(() => {
      (globalThis as { __bloopForceRelay?: boolean }).__bloopForceRelay = true;
    }),
  );
  await status(page, 'relay', 'pass');
  await status(page, 'direct', 'fail');
  await status(page, 'direct-file', 'skip');
  await expect(page.getByTestId('selftest-summary')).toHaveText(/1 of 7 steps failed|2 of 7/);
  expect(await report(page)).toContain('FAIL  Open a direct link');
});

test('a server that does not answer fails the first step and says so', async ({ browser }) => {
  // The socket opens and then nothing is ever said.
  const page = await selfTestPage(browser, (p) => p.routeWebSocket(/selftest-/, () => {}));
  await status(page, 'server', 'fail');
  await expect(step(page, 'server')).toContainText('didn’t answer');
  for (const id of ['key', 'relay', 'direct', 'direct-file']) await status(page, id, 'skip');
  // Storage doesn't need the server, so it is still checked.
  await status(page, 'storage', 'pass');
});
