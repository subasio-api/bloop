// N2: rooms of 1, 2, 4 and 8 people look full: every desk fits inside the room and none overlap.
// With SHOTS=<dir> (npm run shots does not run this one) it also saves a screenshot of each size.
import { expect, test, type Browser, type Page } from '@playwright/test';
import { mkdirSync } from 'node:fs';

const shots = process.env.SHOTS;
const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser, viewport: { width: number; height: number }, theme: 'light' | 'dark') {
  const ctx = await browser.newContext({ viewport, colorScheme: theme, isMobile: viewport.width < 560 });
  open.push(ctx);
  return ctx.newPage();
}

/** Every desk is inside the scene and no two desks overlap. */
async function expectFull(a: Page, others: number) {
  const scene = (await a.getByTestId('scene').boundingBox())!;
  const desks = a.getByTestId('person-card');
  await expect(desks).toHaveCount(others);
  const boxes = [];
  for (let i = 0; i < others; i++) boxes.push((await desks.nth(i).boundingBox())!);
  for (const b of boxes) {
    expect(b.x).toBeGreaterThanOrEqual(scene.x - 1);
    expect(b.y).toBeGreaterThanOrEqual(scene.y - 1);
    expect(b.x + b.width).toBeLessThanOrEqual(scene.x + scene.width + 1);
    expect(b.y + b.height).toBeLessThanOrEqual(scene.y + scene.height + 1);
  }
  for (let i = 0; i < boxes.length; i++)
    for (let j = i + 1; j < boxes.length; j++) {
      const p = boxes[i]!;
      const q = boxes[j]!;
      const apart = p.x + p.width <= q.x + 1 || q.x + q.width <= p.x + 1 || p.y + p.height <= q.y + 1 || q.y + q.height <= p.y + 1;
      expect(apart, `desks ${i} and ${j} overlap`).toBe(true);
    }
}

/** On a phone the room scrolls with the page: your desk and the first guests must be readable, above the send bar. */
async function expectReadable(a: Page, others: number) {
  const bar = (await a.getByRole('region', { name: 'Send files or text' }).boundingBox())!;
  const you = (await a.getByTestId('you-orb').boundingBox())!;
  expect(you.y).toBeGreaterThanOrEqual(0);
  expect(you.y + you.height).toBeLessThanOrEqual(bar.y + 1);
  const desks = a.getByTestId('person-card');
  let seen = 0;
  for (let i = 0; i < others; i++) {
    const b = (await desks.nth(i).boundingBox())!;
    if (b.y >= 0 && b.y + b.height <= bar.y + 1) seen++;
  }
  expect(seen, 'guests fully visible above the send bar').toBeGreaterThanOrEqual(Math.min(others, 3));
}

for (const [name, viewport] of [
  ['desktop', { width: 1440, height: 900 }],
  ['phone', { width: 390, height: 844 }],
] as const) {
  test(`rooms of 1, 2, 4 and 8 people fill the ${name} room`, async ({ browser }) => {
    test.setTimeout(240_000);
    const theme = 'dark';
    const a = await device(browser, viewport, theme);
    await a.goto('/');
    await a.getByRole('button', { name: 'Create Room' }).click();
    await expect(a.getByText('Waiting for someone')).toBeVisible();
    let joined = 0;
    for (const target of [1, 2, 4, 8]) {
      while (joined < target) {
        const p = await device(browser, { width: 500, height: 600 }, theme);
        await p.goto(a.url());
        joined++;
        await expect(a.getByTestId('person-card')).toHaveCount(joined, { timeout: 30_000 });
      }
      await a.waitForTimeout(1200);
      await expectFull(a, target);
      if (name === 'phone') await expectReadable(a, target);
      if (shots) {
        mkdirSync(`${shots}/crowd`, { recursive: true });
        await a.screenshot({ path: `${shots}/crowd/${name}-${target}.png` });
      }
    }
  });
}
