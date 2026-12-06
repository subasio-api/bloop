import { expect, test, type Browser, type BrowserContext, type Page } from '@playwright/test';
import {
  AWKWARD_NAMES,
  bigFile,
  freeGB,
  jpgBytes,
  makeTempDir,
  pdfBytes,
  pngBytes,
  writeSmall,
  type Fixture,
} from './fixtures.ts';
import { join } from 'node:path';

// Runs in the installed browsers (Chrome, Edge, Brave) via `npm run e2e:real`. Files are real paths on disk.

const contexts: BrowserContext[] = [];
test.afterEach(async () => {
  await Promise.all(contexts.splice(0).map((c) => c.close()));
});

interface Pair {
  a: Page;
  b: Page;
  consoleErrors: string[];
}

async function pair(browser: Browser): Promise<Pair> {
  const consoleErrors: string[] = [];
  const pages: Page[] = [];
  for (const who of ['a', 'b']) {
    const ctx = await browser.newContext({ viewport: { width: 1200, height: 900 } });
    contexts.push(ctx);
    const p = await ctx.newPage();
    p.on('console', (m) => {
      if (m.type() === 'error') consoleErrors.push(`[${who}] ${m.text()}`);
    });
    p.on('pageerror', (e) => consoleErrors.push(`[${who}] pageerror: ${e.name}: ${e.message}`));
    pages.push(p);
  }
  const [a, b] = pages;
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  return { a, b, consoleErrors };
}

/** The raw error and step from every failure card on a page, for a readable assertion message. */
async function failures(p: Page): Promise<string[]> {
  const cards = p.getByTestId('transfer-error');
  const out: string[] = [];
  for (let i = 0; i < (await cards.count()); i++) {
    const c = cards.nth(i);
    await c.locator('summary').click().catch(() => {});
    out.push(
      `${await c.innerText().catch(() => '?')} | step=${await c.getByTestId('error-step').textContent().catch(() => '?')} raw=${await c.getByTestId('error-raw').textContent().catch(() => '?')}`,
    );
  }
  return out;
}

/** Sends one picked file from `from` to `to` and waits until it is saved-ready, or fails with the raw details. */
async function transfer(p: Pair, from: Page, to: Page, f: Fixture, timeout = 120_000) {
  await from.getByTestId('file-input').setInputFiles(f.path);
  // The card shows the decoded name (A2): "Lab%20(x).pdf" is displayed as "Lab (x).pdf".
  let shown = f.name;
  try {
    shown = decodeURIComponent(f.name);
  } catch {
    /* not URL-escaped: show as is */
  }
  const card = to.getByTestId('inbox-file').filter({ hasText: shown });
  const done = card.getByRole('button', { name: /Save/ });
  const failed = (page: Page) => page.getByTestId('transfer-error').first();
  const winner = await Promise.race([
    done.waitFor({ timeout }).then(() => 'ok' as const),
    failed(from).waitFor({ timeout }).then(() => 'send-failed' as const),
    failed(to).waitFor({ timeout }).then(() => 'receive-failed' as const),
  ]).catch((e) => `timeout: ${e}`);
  if (winner !== 'ok') {
    const info = [...(await failures(from)), ...(await failures(to))];
    throw new Error(
      `${f.name} (${f.size} bytes) -> ${winner}\nfailure cards:\n${info.join('\n')}\nconsole:\n${p.consoleErrors.join('\n')}`,
    );
  }
}

let dir: string;
test.beforeAll(() => {
  dir = makeTempDir();
});

test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'real browsers only');
});

test('2 MB PDF, PNG and JPG go both ways', async ({ browser }) => {
  const p = await pair(browser);
  const files = [
    writeSmall(dir, 'two-megabytes.pdf', pdfBytes(2 * 1024 * 1024)),
    writeSmall(dir, 'picture.png', pngBytes()),
    writeSmall(dir, 'photo.jpg', jpgBytes()),
  ];
  for (const f of files) {
    await transfer(p, p.a, p.b, f);
    await transfer(p, p.b, p.a, { ...f, name: f.name });
  }
});

test('awkward filenames survive', async ({ browser }) => {
  const p = await pair(browser);
  for (const name of AWKWARD_NAMES) {
    const f = writeSmall(dir, name, pdfBytes(40 * 1024));
    await transfer(p, p.a, p.b, f);
  }
});

test('20 MB PDF goes both ways', async ({ browser }) => {
  const p = await pair(browser);
  const f = writeSmall(dir, 'twenty-megabytes.pdf', pdfBytes(20 * 1024 * 1024));
  await transfer(p, p.a, p.b, f);
  await transfer(p, p.b, p.a, f);
});

test('300 MB file goes both ways', async ({ browser }) => {
  test.setTimeout(10 * 60_000);
  const p = await pair(browser);
  const path = join(dir, 'three-hundred.bin');
  await bigFile(path, 300 * 1024 * 1024);
  const f = { name: 'three-hundred.bin', path, size: 300 * 1024 * 1024 };
  await transfer(p, p.a, p.b, f, 5 * 60_000);
  await transfer(p, p.b, p.a, f, 5 * 60_000);
});

test('2 GB file (real chromium-family browsers, needs 10 GB free)', async ({ browser, browserName }) => {
  test.setTimeout(30 * 60_000);
  test.skip(browserName !== 'chromium', 'chromium-family only');
  test.skip(freeGB() < 10, 'under 10 GB free disk');
  // Known bug, fixed in A2: the receiver's OPFS write throws QuotaExceededError in a fresh browser profile.
  // test.fail flips this into a normal pass check as soon as A2 makes it work (it then errors until removed).
  test.fail(true, 'A2: OPFS quota in fresh profiles');
  const p = await pair(browser);
  const path = join(dir, 'two-gb.bin');
  const size = 2 * 1024 ** 3;
  await bigFile(path, size);
  await transfer(p, p.a, p.b, { name: 'two-gb.bin', path, size }, 25 * 60_000);
});
