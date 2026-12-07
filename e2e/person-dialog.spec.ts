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

test('the person dialog shows the device, renames it locally, and shows the safety code', async ({
  browser,
}) => {
  const a = await device(browser);
  const b = await device(browser);
  const frames: string[] = [];
  a.on('websocket', (ws) => ws.on('framesent', (f) => frames.push(String(f.payload))));
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  await a.getByRole('button', { name: /^More for/ }).click();
  await a.getByRole('menuitem', { name: /Devices and safety/ }).click();
  const dialog = a.getByTestId('person-dialog');
  await expect(dialog).toBeVisible();
  await expect(dialog.getByTestId('person-device')).toHaveCount(1);

  await dialog.getByRole('button', { name: /^Name for .*: rename$/ }).click();
  await dialog.getByLabel(/^Name for/).fill('Zorblax');
  await dialog.getByLabel(/^Name for/).press('Enter');
  await expect(dialog.getByText('Zorblax').first()).toBeVisible();

  await dialog.getByRole('button', { name: 'Verify' }).click();
  await expect(dialog.getByTestId('safety-number')).toBeVisible();

  expect(frames.some((f) => f.includes('Zorblax'))).toBe(false);
});
