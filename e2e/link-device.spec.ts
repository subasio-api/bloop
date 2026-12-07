import { expect, test, type Browser } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser) {
  const ctx = await browser.newContext({ viewport: { width: 1200, height: 900 } });
  open.push(ctx);
  return ctx.newPage();
}

test('Link my device merges both devices as You and nothing reaches the server', async ({
  browser,
}) => {
  const a = await device(browser);
  const b = await device(browser);
  const frames: string[] = [];
  for (const p of [a, b])
    p.on('websocket', (ws) => ws.on('framesent', (f) => frames.push(String(f.payload))));
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);

  await a.getByRole('button', { name: 'Link my device' }).click();
  const code = (await a.getByTestId('link-code').textContent())!.trim();
  expect(code).toMatch(/^bloop-link:[0-9a-f]{64}\.[0-9a-f]{32}$/);

  await b.getByRole('button', { name: 'Link my device' }).click();
  await b.getByRole('button', { name: 'Enter a code' }).click();
  await b.getByLabel('Code from your other device').fill(code);
  await b.getByRole('button', { name: 'Link', exact: true }).click();

  await expect(a.getByTestId('person-card').getByText('You').first()).toBeVisible();
  await expect(b.getByTestId('person-card').getByText('You').first()).toBeVisible();

  // The merge survives a reload.
  await a.reload();
  await expect(a.getByTestId('person-card').getByText('You').first()).toBeVisible();

  const nonce = code.split('.')[1];
  expect(frames.some((f) => f.includes(nonce) || f.includes('"You"'))).toBe(false);
});
