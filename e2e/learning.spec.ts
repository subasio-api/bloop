import { expect, test, type Browser } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

// Playwright's WebKit build on Windows has no WebRTC, so nobody can connect there.
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser) {
  const ctx = await browser.newContext({ viewport: { width: 1200, height: 900 } });
  open.push(ctx);
  return ctx.newPage();
}

test('empty room is just the code, then the first-visit hint shows once', async ({ browser }) => {
  const a = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Share this code to bring someone in')).toBeVisible();
  await expect(a.getByRole('button', { name: 'Copy link' })).toHaveCount(1);
  await expect(a.getByRole('button', { name: 'QR' })).toHaveCount(1);
  await expect(a.getByLabel('Send files or text')).toHaveCount(0);
  await expect(a.getByTestId('first-hint')).toHaveCount(0);

  const b = await device(browser);
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  // The hint shows on the first visit, with its three steps.
  const hint = a.getByTestId('first-hint');
  await expect(hint).toBeVisible();
  await expect(hint).toContainText('Share the code');
  await expect(hint).toContainText('Tap someone to pick them');
  await expect(hint).toContainText('Drop a file or type to send');

  // The other device (a fresh visit) sees it too, and can dismiss it.
  await expect(b.getByTestId('first-hint')).toBeVisible();
  await b.getByRole('button', { name: 'Got it' }).click();
  await expect(b.getByTestId('first-hint')).toHaveCount(0);

  // It never comes back after a reload, even though a never dismissed it.
  await a.reload();
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(a.getByTestId('first-hint')).toHaveCount(0);
});

test('Send says why it is disabled', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  const send = a.getByRole('button', { name: 'Send', exact: true });
  // A lone device is always picked, so a second one is needed to be able to pick nobody.
  const c = await device(browser);
  await c.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(2);
  // Everyone present starts picked, so the first reason is the empty message.
  await expect(send).toBeDisabled();
  await expect(a.getByTestId('send-why')).toHaveText('Add a file or message');
  await a.getByRole('button', { name: 'Clear' }).click();
  await expect(a.getByTestId('send-why')).toHaveText('Pick someone first');
  await a.getByRole('button', { name: 'Select all' }).click();
  await a.getByLabel('Message or text to send').fill('hi');
  await expect(a.getByTestId('send-why')).toHaveCount(0);
  await expect(send).toBeEnabled();
});

test('join accepts a messy pasted code and joins on Enter', async ({ browser }) => {
  const a = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  const code = (await a.getByTestId('room-code').textContent())!; // e.g. tiger-42-moon
  const messy = `  ${code.toUpperCase().replace(/-/g, '  ')} `;

  const b = await device(browser);
  await b.goto('/join');
  await b.getByLabel('Room code').fill(messy);
  await b.keyboard.press('Enter');
  await expect(b.getByTestId('room-code')).toHaveText(code);
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  // A pasted link without the https:// works too.
  const c = await device(browser);
  await c.goto('/join');
  await c.getByLabel('Room code').fill(a.url().replace(/^https?:\/\//, ''));
  await c.keyboard.press('Enter');
  await expect(c.getByTestId('room-code')).toHaveText(code);
});
