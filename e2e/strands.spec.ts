import { expect, test, type Page } from '@playwright/test';

// Playwright's WebKit build on Windows has no WebRTC, so nobody can connect there.
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

/** Pretends the tab is hidden (or shown again), the way a browser tells the page. */
async function setHidden(p: Page, hidden: boolean) {
  await p.evaluate((h) => {
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => (h ? 'hidden' : 'visible') });
    document.dispatchEvent(new Event('visibilitychange'));
  }, hidden);
}

const tipState = (p: Page) =>
  p.evaluate(() =>
    document
      .querySelector('[data-testid="cable"] .strand-tip')!
      .getAnimations()
      .map((a) => a.playState),
  );

test('a fiber strand runs its travelling tip, and stops while the tab is hidden', async ({ browser }) => {
  const ctxs = [await browser.newContext(), await browser.newContext()];
  try {
    const [a, b] = await Promise.all(ctxs.map((c) => c.newPage()));
    await a.goto('/');
    await a.getByRole('button', { name: 'Create Room' }).click();
    await expect(a.getByText('Waiting for someone to join')).toBeVisible();
    await b.goto(a.url());
    await expect(a.getByTestId('cable')).toHaveCount(1);

    // Gradient strand under a travelling tip.
    await expect(a.locator('[data-testid="cable"] linearGradient stop')).toHaveCount(6);
    await expect(a.getByTestId('cables')).toHaveAttribute('data-paused', 'false');
    await expect.poll(() => tipState(a)).toEqual(['running']);

    await setHidden(a, true);
    await expect(a.getByTestId('cables')).toHaveAttribute('data-paused', 'true');
    await expect.poll(() => tipState(a)).toEqual(['paused']);
    // The colour shift (SVG clock) is paused as well.
    expect(await a.evaluate(() => document.querySelector('svg[data-testid="cables"]')!.animationsPaused())).toBe(true);

    await setHidden(a, false);
    await expect.poll(() => tipState(a)).toEqual(['running']);
    expect(await a.evaluate(() => document.querySelector('svg[data-testid="cables"]')!.animationsPaused())).toBe(false);
  } finally {
    await Promise.all(ctxs.map((c) => c.close()));
  }
});
