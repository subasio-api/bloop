// Several files picked at once go together, and every one of them arrives whole.
import { randomBytes } from 'node:crypto';
import { expect, test, type Browser, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
const logs: string[] = [];
test.afterEach(async () => {
  const info = test.info();
  if (info.status !== info.expectedStatus)
    await info.attach('console', { body: logs.join('\n'), contentType: 'text/plain' });
  logs.length = 0;
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser, name: string) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  open.push(ctx);
  const page = await ctx.newPage();
  page.on('console', (m) => logs.push(`${name}: ${m.text()}`));
  return page;
}

async function pair(browser: Browser) {
  const a = await device(browser, 'a');
  const b = await device(browser, 'b');
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  return { a, b };
}

const files = (count: number, bytes: number) =>
  Array.from({ length: count }, (_, i) => ({
    name: `file-${i}.bin`,
    mimeType: 'application/octet-stream',
    buffer: randomBytes(bytes),
  }));

/** "Save" only appears once every byte arrived and the file's hash matched. */
const arrived = (p: Page, n: number) =>
  expect(p.getByTestId('save')).toHaveCount(n, { timeout: 60_000 });

test('thirty files picked at once all arrive whole', async ({ browser }) => {
  const { a, b } = await pair(browser);
  await a.getByTestId('file-input').setInputFiles(files(30, 100 * 1024));
  await arrived(b, 30);
  await expect(a.getByText(/Couldn’t send/)).toHaveCount(0);
  await expect(b.getByText(/Didn’t arrive/)).toHaveCount(0);
});

test('a big file and small ones sent together keep their bytes apart', async ({ browser }) => {
  const { a, b } = await pair(browser);
  const [big] = files(1, 40 * 1024 * 1024);
  await a
    .getByTestId('file-input')
    .setInputFiles([{ ...big, name: 'big.bin' }, ...files(3, 3 * 1024 * 1024)]);
  await arrived(b, 4);
});
