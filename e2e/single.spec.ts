import { expect, test, type Browser } from '@playwright/test';
import { spawnSync } from 'node:child_process';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { tempDirs } from './fixtures.ts';

// `npm run build:single`: the whole app as one html file. Two copies of it, opened from disk, meet over
// the local Nostr relay and tracker, and a file goes from one to the other.
const temp = tempDirs();
const open: { close(): Promise<void> }[] = [];
let out = '';
let page = '';

test.beforeEach(({ browserName }) => {
  test.skip(browserName !== 'chromium', 'The file: page is checked in Chromium');
});

test.beforeAll(() => {
  out = temp.make();
  const run = spawnSync('npx', ['vite', 'build', '--outDir', out, '--emptyOutDir'], {
    cwd: 'web',
    shell: true,
    encoding: 'utf8',
    env: {
      ...process.env,
      VITE_SINGLE: '1',
      VITE_NOSTR_RELAYS: `ws://127.0.0.1:${process.env.E2E_NOSTR_PORT ?? '7447'}`,
      VITE_TRACKERS: `ws://127.0.0.1:${process.env.E2E_TRACKER_PORT ?? '7448'}`,
      VITE_IROH_RELAYS: `ws://127.0.0.1:${process.env.E2E_IROH_PORT ?? '7449'}`,
    },
  });
  expect(run.status, run.stdout + run.stderr).toBe(0);
  page = pathToFileURL(join(out, 'index.html')).href;
});

test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.afterAll(() => temp.remove());

async function copy(browser: Browser) {
  const ctx = await browser.newContext({ storageState: undefined });
  open.push(ctx);
  await ctx.addInitScript(() => localStorage.setItem('bloop-pref:onboarded', 'true'));
  return ctx.newPage();
}

test('is one file with nothing else to load', () => {
  expect(readdirSync(out)).toEqual(['index.html']);
  const html = readFileSync(join(out, 'index.html'), 'utf8');
  expect(html).not.toMatch(/<script[^>]+src=|<link[^>]+(stylesheet|modulepreload)/);
  expect(html).toMatch(/Content-Security-Policy" content="default-src 'none'; script-src 'sha256-/);
});

test('two copies opened from disk connect and send a file', async ({ browser }) => {
  test.setTimeout(120_000);
  const errors: string[] = [];
  const a = await copy(browser);
  const b = await copy(browser);
  for (const p of [a, b]) p.on('pageerror', (e) => errors.push(e.message));
  await a.goto(page);
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  await b.goto(a.url());
  await a
    .getByTestId('join-request')
    .getByRole('button', { name: 'Allow' })
    .click({ timeout: 30_000 });
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);

  const path = join(temp.make(), 'from disk.txt');
  writeFileSync(path, 'sent from a page opened from disk');
  await a.locator('input[type=file]').first().setInputFiles(path);
  const card = b.getByTestId('inbox-file');
  await expect(card).toContainText('from disk.txt');
  const accept = card.getByTestId('accept-file');
  if (await accept.isVisible()) await accept.click();
  await expect(card.getByTestId('save')).toBeVisible({ timeout: 30_000 });
  expect(errors).toEqual([]);
});
