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

test('a lone device is selected automatically, and the choice survives a send and a reload', async ({
  browser,
}) => {
  const a = await device(browser);
  const b = await device(browser);
  const c = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  // One other device: no choice to make, no All chip, and Send is not blocked by "Pick someone first".
  const picker = a.getByTestId('recipients');
  await expect(picker.getByTestId('recipient')).toHaveCount(1);
  await expect(picker.getByTestId('recipient-all')).toHaveCount(0);
  await a.getByLabel('Message or text to send').fill('hello lone');
  await expect(a.getByRole('button', { name: 'Send', exact: true })).toBeEnabled();

  // A second device arrives: unpick the first person.
  await c.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(2);
  await expect(picker.getByTestId('recipient-all')).toHaveAttribute('aria-pressed', 'true');
  const key = await picker.getByTestId('recipient').first().getAttribute('data-key');
  const mine = (p: typeof a) =>
    p.locator(`[data-testid="recipient"][data-key="${key}"]`).getByRole('button').first();
  const first = mine(a);
  await first.click();
  await expect(first).toHaveAttribute('aria-pressed', 'false');
  await expect(picker.getByTestId('recipient-all')).toHaveAttribute('aria-pressed', 'false');

  // Sending does not reset it.
  await a.getByLabel('Message or text to send').fill('hello one');
  await a.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(first).toHaveAttribute('aria-pressed', 'false');

  // Nor does a reload.
  await a.reload();
  await expect(a.getByTestId('person-card')).toHaveCount(2);
  await expect(mine(a)).toHaveAttribute('aria-pressed', 'false');

  // All chip picks everyone again.
  await a.getByTestId('recipient-all').click();
  await expect(a.getByTestId('recipient-all')).toHaveAttribute('aria-pressed', 'true');
});
