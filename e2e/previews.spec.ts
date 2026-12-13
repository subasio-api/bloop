// Item 24: previews first (one contact sheet arrives at once, each original waits for a yes, even from a
// device that is always accepted) and a handoff (files and a "start here" note arrive as one folder).
import { readFileSync } from 'node:fs';
import { expect, test, type Browser, type Page } from '@playwright/test';
import { pngBytes } from './fixtures.ts';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser, name: string) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  open.push(ctx);
  await ctx.addInitScript(
    (n) => {
      // Asking off: only a held original may still ask.
      localStorage.setItem('bloop-pref:askFirst', 'false');
      if (!localStorage.getItem('bloop-pref:userName')) localStorage.setItem('bloop-pref:userName', JSON.stringify(n));
    },
    name,
  );
  await ctx.addInitScript(() => Reflect.deleteProperty(window, 'showSaveFilePicker'));
  return ctx.newPage();
}

async function pair(browser: Browser): Promise<[Page, Page]> {
  const a = await device(browser, 'Sam');
  const b = await device(browser, 'Bea');
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  return [a, b];
}

test('the contact sheet arrives at once and each original waits for a yes', async ({ browser }) => {
  const [a, b] = await pair(browser);
  await a.getByRole('button', { name: 'Previews and handoff' }).click();
  await a.getByTestId('preview-input').setInputFiles([
    { name: 'one.png', mimeType: 'image/png', buffer: pngBytes() },
    { name: 'two.png', mimeType: 'image/png', buffer: pngBytes() },
  ]);
  await expect(a.getByTestId('preview-report')).toContainText('The 2 originals');
  await a.getByRole('button', { name: 'Send previews first' }).click();

  // The sheet is taken without asking and can be saved.
  const sheet = b.getByTestId('inbox-file').filter({ hasText: 'photos (previews).jpg' });
  const download = b.waitForEvent('download');
  await sheet.getByTestId('save').click({ timeout: 60_000 });
  const got = readFileSync(await (await download).path());
  expect([...got.subarray(0, 2)]).toEqual([0xff, 0xd8]);

  // Both originals are only offered: Accept and Decline, nothing received.
  const one = b.getByTestId('inbox-file').filter({ hasText: 'one.png' });
  const two = b.getByTestId('inbox-file').filter({ hasText: 'two.png' });
  await expect(one.getByTestId('accept-file')).toBeVisible({ timeout: 30_000 });
  await expect(two.getByTestId('accept-file')).toBeVisible();
  await expect(one.getByTestId('save')).toHaveCount(0);

  // Saying yes to one brings only that one.
  await one.getByTestId('accept-file').click();
  await expect(one.getByTestId('save')).toBeVisible({ timeout: 60_000 });
  await expect(two.getByTestId('accept-file')).toBeVisible();
  await expect(two.getByTestId('save')).toHaveCount(0);
});

test('a handoff arrives as one folder with its start-here note', async ({ browser }) => {
  const [a, b] = await pair(browser);
  await a.getByRole('button', { name: 'Previews and handoff' }).click();
  await a.getByRole('tab', { name: 'Pack a handoff' }).click();
  await a.getByLabel('Name of the handoff').fill('Q3 plan');
  await a.getByLabel(/Note for/).fill('Read the deck first.');
  await a.getByTestId('handoff-input').setInputFiles([
    { name: 'deck.png', mimeType: 'image/png', buffer: pngBytes() },
    { name: 'numbers.txt', mimeType: 'text/plain', buffer: Buffer.from('1,2,3') },
  ]);
  await expect(a.getByTestId('handoff-report')).toContainText('one folder, “Q3 plan”');
  await a.getByRole('button', { name: 'Send handoff' }).click();

  const card = b.getByTestId('inbox-folder');
  await expect(card.getByTestId('folder-name')).toHaveText('Q3 plan', { timeout: 60_000 });
  await expect(card.getByTestId('folder-count')).toContainText('3 files', { timeout: 60_000 });
  await expect(card.getByTestId('folder-progress')).toHaveText('3 of 3 arrived', { timeout: 60_000 });
});
