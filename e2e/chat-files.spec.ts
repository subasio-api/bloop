import { expect, test, type Browser } from '@playwright/test';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tempDirs } from './fixtures.ts';

const temp = tempDirs();
const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
  temp.remove();
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  open.push(ctx);
  return ctx.newPage();
}

test('chat text stays in Chat, snippets stay in Files, long text folds', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  const chatBox = a.getByRole('textbox', { name: 'Chat message' });
  await chatBox.fill('only in chat');
  await a.getByRole('button', { name: 'Send chat message' }).click();
  await expect(b.getByTestId('chat-list')).toContainText('only in chat');
  await expect(b.getByTestId('inbox-text')).toHaveCount(0);

  await a.getByLabel('Message or text to send').fill('only a snippet');
  await a.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(b.getByTestId('inbox-text')).toContainText('only a snippet');
  await expect(b.getByTestId('chat-list')).not.toContainText('only a snippet');

  const long = 'w'.repeat(2000);
  await chatBox.fill(long);
  await a.getByRole('button', { name: 'Send chat message' }).click();
  const list = b.getByTestId('chat-list');
  await expect(list.getByRole('button', { name: 'Show more' })).toBeVisible();
  await expect(list).not.toContainText(long);
  await list.getByRole('button', { name: 'Show more' }).click();
  await expect(list).toContainText(long);
  await list.getByRole('button', { name: 'Show less' }).click();
  await expect(list).not.toContainText(long);
});

test('cancelling a file while it arrives removes it and shows the sender no error', async ({ browser }) => {
  test.setTimeout(120_000);
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  const path = join(temp.make(), 'big.bin');
  writeFileSync(path, Buffer.alloc(300 * 1024 * 1024, 7));
  await a.locator('input[type=file]').first().setInputFiles(path);

  const card = b.getByTestId('inbox-file');
  await expect(card.getByTestId('cancel-receive')).toBeVisible({ timeout: 30_000 });
  await card.getByTestId('cancel-receive').click();
  await expect(b.getByTestId('inbox-file')).toHaveCount(0);
  // Give the sender time to hear it; it must not report a failure.
  await a.waitForTimeout(1500);
  await expect(a.getByText(/Couldn’t send/)).toHaveCount(0);
});

test('the sender can cancel a file while it is going out', async ({ browser }) => {
  test.setTimeout(120_000);
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  const path = join(temp.make(), 'big.bin');
  writeFileSync(path, Buffer.alloc(300 * 1024 * 1024, 7));
  await a.locator('input[type=file]').first().setInputFiles(path);

  await expect(b.getByTestId('inbox-file').getByTestId('cancel-receive')).toBeVisible({ timeout: 30_000 });
  await a.getByTestId('cancel-send').click({ timeout: 30_000 });
  await expect(b.getByTestId('inbox-file')).toHaveCount(0);
  await expect(a.getByTestId('cancel-send')).toHaveCount(0);
  await a.waitForTimeout(1500);
  await expect(a.getByText(/Couldn’t send/)).toHaveCount(0);
  await expect(b.getByText(/Didn’t arrive/)).toHaveCount(0);
});

test('pausing a file stops the bytes and resuming continues', async ({ browser }) => {
  test.setTimeout(120_000);
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  const path = join(temp.make(), 'big.bin');
  writeFileSync(path, Buffer.alloc(300 * 1024 * 1024, 7));
  await a.locator('input[type=file]').first().setInputFiles(path);

  const card = b.getByTestId('inbox-file');
  await expect(card.getByTestId('pause-receive')).toBeVisible({ timeout: 30_000 });
  await card.getByTestId('pause-receive').click();
  await expect(card.getByTestId('pause-receive')).toHaveText('Resume');
  // The fill's exact width: the rounded percentage hides megabytes of a file this size.
  const fill = card.getByRole('progressbar').locator('div');
  const at = () => fill.evaluate((e) => parseFloat((e as HTMLElement).style.width));
  // What the sender had already handed to the connection (a few MB) still lands, and on a link that has
  // only just opened that takes seconds. So first wait for the bar to come to rest.
  let last = -1;
  await expect
    .poll(async () => last === (last = await at()), { intervals: [3000], timeout: 30_000 })
    .toBe(true);
  const frozen = await at();
  await b.waitForTimeout(1500);
  expect(await at()).toBe(frozen);
  await card.getByTestId('pause-receive').click();
  await expect.poll(at, { timeout: 30_000 }).toBeGreaterThan(frozen);
});

test('ask-first: a declined file never transfers, an accepted one arrives', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  await b.addInitScript(() => localStorage.setItem('bloop-pref:askFirst', 'true'));
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  const dir = temp.make();
  const no = join(dir, 'no thanks.bin');
  const yes = join(dir, 'yes please.bin');
  writeFileSync(no, Buffer.alloc(3 * 1024 * 1024, 1));
  writeFileSync(yes, Buffer.alloc(1024 * 1024, 2));

  await a.locator('input[type=file]').first().setInputFiles(no);
  const card = b.getByTestId('inbox-file');
  await expect(card).toContainText('no thanks.bin');
  await expect(card.getByTestId('accept-file')).toBeVisible();
  // Nothing moves while it waits: no progress, no speed line.
  await b.waitForTimeout(1000);
  await expect(card.getByTestId('speed')).toHaveCount(0);
  await card.getByTestId('decline-file').click();
  await expect(b.getByTestId('inbox-file')).toHaveCount(0);
  await a.waitForTimeout(1000);
  await expect(a.getByText(/Couldn’t send/)).toHaveCount(0);

  await a.locator('input[type=file]').first().setInputFiles(yes);
  await expect(card).toContainText('yes please.bin');
  await card.getByTestId('accept-file').click();
  await expect(card.getByTestId('save')).toBeVisible({ timeout: 30_000 });
});

test('request a file: the other person sees a card and choosing files sends them', async ({
  browser,
}) => {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  await a.getByRole('button', { name: /^More for/ }).click();
  await a.getByRole('menuitem', { name: /Request a file/ }).click();
  await a.getByRole('textbox', { name: /Short note/ }).fill('the lab report');
  await a.getByTestId('request-send').click();

  const ask = b.getByTestId('inbox-ask');
  await expect(ask).toContainText('the lab report');
  const path = join(temp.make(), 'report.txt');
  writeFileSync(path, 'hello report');
  await ask.getByTestId('ask-input').setInputFiles(path);
  await expect(b.getByTestId('inbox-ask')).toHaveCount(0);
  await expect(a.getByTestId('inbox-file')).toContainText('report.txt');
  await expect(a.getByTestId('save')).toBeVisible({ timeout: 15_000 });
});
