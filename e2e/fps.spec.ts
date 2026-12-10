import { expect, test, type Browser } from '@playwright/test';
import { tempDirs } from './fixtures.ts';

// Frame rate of a room with the fiber strands running (desktop budget: 55 fps or more).
const temp = tempDirs();
const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
  temp.remove();
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName !== 'chromium', 'Frame timing is measured in Chromium');
});

async function page(browser: Browser) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  open.push(ctx);
  return ctx.newPage();
}

test('a room with two other people and moving strands holds 55 fps', async ({ browser }) => {
  test.setTimeout(90_000);
  const a = await page(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  const peers = [await page(browser), await page(browser)];
  for (const p of peers) await p.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(2);
  await expect(a.getByTestId('cable')).toHaveCount(2);
  await a.waitForTimeout(1500);
  // The test's other pages share this browser's software-rendered GPU process; a person has one visible
  // room. Hiding the peers' pages measures the room alone (with all three animating it reads about 42 fps).
  for (const p of peers) await p.evaluate(() => (document.body.style.display = 'none'));
  const fps = await a.evaluate(
    () =>
      new Promise<number>((resolve) => {
        let frames = 0;
        const start = performance.now();
        const tick = (now: number) => {
          frames++;
          if (now - start >= 5000) resolve((frames * 1000) / (now - start));
          else requestAnimationFrame(tick);
        };
        requestAnimationFrame(tick);
      }),
  );
  console.log(`room fps: ${fps.toFixed(1)}`);
  expect(fps).toBeGreaterThanOrEqual(55);
});
