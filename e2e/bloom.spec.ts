import { expect, test, type Browser, type Page } from '@playwright/test';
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

/** Counts how many bloom bursts have been drawn on this page (a burst lives about a second). */
const watchBlooms = (p: Page) =>
  p.evaluate(() => {
    const w = window as unknown as { __blooms: number };
    w.__blooms = 0;
    new MutationObserver((rs) => {
      for (const r of rs)
        r.addedNodes.forEach((n) => {
          if (n instanceof Element && n.getAttribute('data-testid') === 'bloom') w.__blooms++;
        });
    }).observe(document.body, { childList: true, subtree: true });
  });
const blooms = (p: Page) => p.evaluate(() => (window as unknown as { __blooms: number }).__blooms);

async function sendOne(a: Page, b: Page) {
  const path = join(temp.make(), 'hello.txt');
  writeFileSync(path, 'hello bloom');
  await a.locator('input[type=file]').first().setInputFiles(path);
  const card = b.getByTestId('inbox-file');
  await expect(card).toHaveCount(1, { timeout: 30_000 });
  const accept = card.getByRole('button', { name: /Accept/ });
  if (await accept.count()) await accept.click();
  await expect(card).toContainText('hello.txt');
}

async function room(browser: Browser, reduce: boolean) {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('cable')).toHaveCount(1);
  if (reduce) {
    await b.getByTestId('settings').click();
    await b.getByRole('checkbox', { name: 'Reduce effects' }).check();
    await b.keyboard.press('Escape');
  }
  await watchBlooms(b);
  await sendOne(a, b);
  return { a, b };
}

test('a file arriving bursts into a fiber bloom at your desk', async ({ browser }) => {
  test.setTimeout(90_000);
  const { b } = await room(browser, false);
  await expect.poll(() => blooms(b)).toBe(1);
  // The burst goes away by itself.
  await expect(b.getByTestId('bloom')).toHaveCount(0, { timeout: 5_000 });
});

test('Reduce effects draws no bloom and no glow, and holds the wordmark still', async ({ browser }) => {
  test.setTimeout(90_000);
  const { b } = await room(browser, true);
  await b.waitForTimeout(1500);
  expect(await blooms(b)).toBe(0);
  const calm = await b.evaluate(() => {
    const css = getComputedStyle(document.documentElement);
    const word = document.querySelector('[data-testid="wordmark"]');
    return {
      glow: css.getPropertyValue('--strand-glow').trim(),
      wordmark: word ? getComputedStyle(word).animationName : 'none',
    };
  });
  expect(calm.glow).toBe('0');
  expect(calm.wordmark).toBe('none');
});

test('the wordmark is filled with the strand colours, and primary buttons glow', async ({ page }) => {
  await page.goto('/');
  const word = page.getByTestId('wordmark').first();
  const style = await word.evaluate((el) => {
    const s = getComputedStyle(el);
    return { image: s.backgroundImage, clip: s.backgroundClip };
  });
  expect(style.image).toContain('linear-gradient');
  expect(style.clip).toBe('text');
  const btn = page.locator('.btn.tone-violet').first();
  await expect(btn).toBeVisible();
  const shadow = await btn.evaluate((el) => getComputedStyle(el).boxShadow);
  // The glowing edge, the soft glow and the elevation: more than one layer.
  expect(shadow.match(/rgba?\(|color\(/g)!.length).toBeGreaterThan(2);
});
