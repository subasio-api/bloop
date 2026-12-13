// B5: the sending speed cap holds throughput down, and a metered connection holds sending until the
// person says "Send anyway".
import { randomBytes } from 'node:crypto';
import { expect, test, type Browser, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser, name: string, init?: () => void) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  open.push(ctx);
  await ctx.addInitScript(
    (n) => {
      localStorage.setItem('bloop-pref:askFirst', 'false');
      if (!localStorage.getItem('bloop-pref:userName')) localStorage.setItem('bloop-pref:userName', JSON.stringify(n));
    },
    name,
  );
  if (init) await ctx.addInitScript(init);
  return ctx.newPage();
}

async function pair(a: Page, b: Page) {
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
}

const MB = 1024 * 1024;

test('a 1 MB/s cap makes 5 MB take at least 4 seconds, and the file still arrives whole', async ({ browser }) => {
  const a = await device(browser, 'Sam', () => localStorage.setItem('bloop-pref:capMBps', '1'));
  const b = await device(browser, 'Bea');
  await pair(a, b);
  const t0 = Date.now();
  await a.getByTestId('file-input').setInputFiles({ name: 'slow.bin', mimeType: 'application/octet-stream', buffer: randomBytes(5 * MB) });
  const card = b.getByTestId('inbox-file').filter({ hasText: 'slow.bin' });
  await expect(card.getByTestId('save')).toBeVisible({ timeout: 60_000 });
  const took = Date.now() - t0;
  expect(took).toBeGreaterThanOrEqual(4000);
  await expect(card).toContainText('5.0 MB');
});

// A bigger file than the capped one, so a few seconds of setting up (reading the file, loading the
// file layer, the offer) can't hide a hold-back: at 1 MB/s 20 MB would take 20 s; it must take under
// 10 s, at least 2 MB/s, which is stricter than the old 5 MB in 4 s.
test('without a cap a file is not held back', async ({ browser }) => {
  const a = await device(browser, 'Sam');
  const b = await device(browser, 'Bea');
  await pair(a, b);
  const t0 = Date.now();
  await a.getByTestId('file-input').setInputFiles({ name: 'fast.bin', mimeType: 'application/octet-stream', buffer: randomBytes(20 * MB) });
  await expect(b.getByTestId('inbox-file').filter({ hasText: 'fast.bin' }).getByTestId('save')).toBeVisible({
    timeout: 60_000,
  });
  expect(Date.now() - t0).toBeLessThan(10_000);
});

test('on mobile data sending waits, and Send anyway lets it go', async ({ browser }) => {
  const a = await device(browser, 'Sam', () => {
    const fake = Object.assign(new EventTarget(), { type: 'cellular', saveData: false });
    Object.defineProperty(navigator, 'connection', { value: fake, configurable: true });
  });
  const b = await device(browser, 'Bea');
  await pair(a, b);
  await a.getByTestId('file-input').setInputFiles({ name: 'metered.bin', mimeType: 'application/octet-stream', buffer: randomBytes(MB) });
  await expect(a.getByTestId('hold-note')).toBeVisible({ timeout: 30_000 });
  const card = b.getByTestId('inbox-file').filter({ hasText: 'metered.bin' });
  await b.waitForTimeout(1500);
  await expect(card.getByTestId('save')).toHaveCount(0);
  await a.getByRole('button', { name: 'Send anyway' }).click();
  await expect(card.getByTestId('save')).toBeVisible({ timeout: 30_000 });
  await expect(a.getByTestId('hold-note')).toHaveCount(0);
});

test('the kept list shows what was sent and received, survives a reload, and clears', async ({ browser }) => {
  const a = await device(browser, 'Sam');
  const b = await device(browser, 'Bea');
  await pair(a, b);
  await a.getByTestId('file-input').setInputFiles({ name: 'trip.txt', mimeType: 'text/plain', buffer: Buffer.from('hello') });
  await expect(b.getByTestId('inbox-file').filter({ hasText: 'trip.txt' }).getByTestId('save')).toBeVisible({
    timeout: 30_000,
  });
  await expect(a.getByText('Delivered')).toBeVisible({ timeout: 30_000 });

  const opened = async (p: Page) => {
    await p.getByTestId('settings').click();
    return p.getByTestId('history-list');
  };
  await expect(await opened(a)).toContainText('trip.txt');
  await expect(a.getByTestId('history-list')).toContainText('to Bea');
  await a.keyboard.press('Escape');
  await expect(await opened(b)).toContainText('from Sam');
  await b.keyboard.press('Escape');

  // Kept on the device: still there after a reload.
  await b.reload();
  await expect(await opened(b)).toContainText('trip.txt');
  await b.getByRole('button', { name: 'Clear this list' }).click();
  await expect(b.getByTestId('history-empty')).toBeVisible();
  await b.keyboard.press('Escape');
  await b.reload();
  await b.getByTestId('settings').click();
  await expect(b.getByTestId('history-empty')).toBeVisible();
});
