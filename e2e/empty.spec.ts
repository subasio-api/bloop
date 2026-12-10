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

test('an empty room shows the code to share, then the first guest is picked without a tap', async ({
  browser,
}) => {
  const a = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();

  // The code and the invitation are the room itself; no recipient line, no send bar yet.
  await expect(a.getByRole('heading', { name: 'Share this code to bring someone in' })).toBeVisible();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  await expect(a.getByRole('button', { name: 'Copy link' })).toBeVisible();
  await expect(a.getByText(/nobody here yet/i)).toHaveCount(0);
  await expect(a.getByTestId('recipients')).toHaveCount(0);

  // While the guest is still connecting the send bar says what it waits for.
  await a.evaluate(() => {
    const w = window as unknown as { __waitText: boolean };
    w.__waitText = false;
    new MutationObserver(() => {
      const box = document.querySelector('[aria-label="Send files or text"]');
      if (box?.textContent?.includes('Waiting for someone to join')) w.__waitText = true;
    }).observe(document.body, { childList: true, subtree: true, characterData: true });
  });
  const b = await device(browser);
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  // One guest: picked already, and Send works at once.
  const only = a.getByTestId('recipients').getByTestId('recipient').first().getByRole('button').first();
  await expect(only).toHaveAttribute('aria-pressed', 'true');
  await a.getByLabel('Message or text to send').fill('hello');
  await expect(a.getByRole('button', { name: 'Send', exact: true })).toBeEnabled();
  await expect(a.getByTestId('send-why')).toHaveCount(0);
  await expect(a.getByText(/nobody here yet/i)).toHaveCount(0);
  expect(await a.evaluate(() => (window as unknown as { __waitText: boolean }).__waitText)).toBe(true);
});
