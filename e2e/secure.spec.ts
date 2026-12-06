import { expect, test, type Browser, type Page } from '@playwright/test';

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

/** `a` hosts a room that `b` joins. */
async function pair(browser: Browser) {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  return { a, b };
}

const lock = (p: Page) => p.getByRole('button', { name: /^Security with/ });

test('the header says the room is encrypted and counts who is connected', async ({ browser }) => {
  const { a, b } = await pair(browser);
  await expect(a.getByTestId('status')).toHaveText('Encrypted · 2 connected');
  await expect(b.getByTestId('status')).toHaveText('Encrypted · 2 connected');
});

test('the security panel shows the connection and a verified match survives a reload', async ({
  browser,
}) => {
  const { a } = await pair(browser);
  await lock(a).click();
  const panel = a.getByTestId('security-panel');
  await expect(panel).toContainText('End-to-end encrypted');
  await expect(panel).toContainText(/Direct|relay/);
  await expect(panel.getByTestId('safety-code').locator('li')).toHaveCount(4);
  await panel.getByRole('button', { name: 'They match' }).click();
  await expect(a.getByTestId('verified')).toBeVisible();

  await a.reload();
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(a.getByTestId('verified')).toBeVisible();
  await lock(a).click();
  await expect(a.getByTestId('security-panel')).toContainText('Verified');
});

test('saying the codes do not match disconnects that device and warns', async ({ browser }) => {
  const { a } = await pair(browser);
  await lock(a).click();
  await a.getByTestId('security-panel').getByRole('button', { name: 'They don’t match' }).click();
  await expect(a.getByTestId('person-card')).toHaveCount(0);
  await expect(a.getByTestId('warning')).toContainText('didn’t match');
  // It stays gone: the other device may retry, but it is ignored.
  await a.waitForTimeout(3000);
  await expect(a.getByTestId('person-card')).toHaveCount(0);
});

test('a locked room refuses a new joiner until it is unlocked', async ({ browser }) => {
  const { a } = await pair(browser);
  await a.getByRole('button', { name: 'Lock room' }).click();
  await expect(a.getByTestId('status')).toContainText('Locked');

  const c = await device(browser);
  await c.goto(a.url());
  await expect(c.getByRole('alert')).toContainText('This room is locked');
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  await a.getByRole('button', { name: 'Unlock room' }).click();
  await expect(a.getByRole('button', { name: 'Lock room' })).toBeVisible();
  const d = await device(browser);
  await d.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(2);
});

test('a device that did not create the room cannot lock it', async ({ browser }) => {
  const { a, b } = await pair(browser);
  await expect(b.getByRole('button', { name: 'Lock room' })).toHaveCount(0);
  // Even a hand-made request with a made-up token changes nothing.
  await b.evaluate(() =>
    (window as unknown as { __bloop: { signal(m: unknown): void } }).__bloop.signal({
      t: 'lock',
      token: 'not-the-token',
      on: true,
    }),
  );
  await b.waitForTimeout(500);
  await expect(a.getByTestId('status')).not.toContainText('Locked');
  const c = await device(browser);
  await c.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(2);
});

test('the host can reload and still lock the room', async ({ browser }) => {
  const { a } = await pair(browser);
  await a.reload();
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await a.getByRole('button', { name: 'Lock room' }).click();
  await expect(a.getByTestId('status')).toContainText('Locked');
});
