import { expect, test, type Browser, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function page(browser: Browser) {
  const ctx = await browser.newContext();
  open.push(ctx);
  return ctx.newPage();
}

async function createRoom(p: Page) {
  await p.goto('/');
  await p.getByRole('button', { name: 'Create Room' }).click();
  await expect(p.getByText('Waiting for someone to join')).toBeVisible();
  return new URL(p.url());
}

const cards = (p: Page) => p.getByTestId('person-card');

test('a device that types the code by hand connects', async ({ browser }) => {
  const a = await page(browser);
  const b = await page(browser);
  const link = await createRoom(a);
  // The link's fragment is `words.secret`; only the words are spoken (the joiner asks the host for the secret).
  const [w1, w2] = link.hash.slice(1).split('.')[0].split('-');
  const code = `${w1}-${link.pathname.split('/')[2]}-${w2}`;
  await b.goto('/join');
  await b.getByLabel('Room code').fill(code);
  await b.getByRole('button', { name: 'Join', exact: true }).click();
  await expect(cards(a)).toHaveCount(1);
  await expect(cards(b)).toHaveCount(1);
});

test('reloading mid-connect leaves no ghost behind', async ({ browser }) => {
  const a = await page(browser);
  const b = await page(browser);
  const link = await createRoom(a);
  await b.goto(link.href);
  // Reload straight away, while the first handshake may still be running.
  await b.reload();
  await expect(cards(b)).toHaveCount(1);
  await expect(cards(a)).toHaveCount(1);
  // Give any leftover half-open attempt time to show up as a pending chip.
  await a.waitForTimeout(3000);
  await expect(cards(a)).toHaveCount(1);
  await expect(a.getByText(/Connecting…|Checking the room code…/)).toHaveCount(0);
});

/** The device ignores the other's network candidates until unblocked: no direct path can form. */
const blockIce = (p: Page) =>
  p.addInitScript(() => {
    const w = window as unknown as { __blockIce: boolean };
    w.__blockIce = true;
    const add = RTCPeerConnection.prototype.addIceCandidate;
    RTCPeerConnection.prototype.addIceCandidate = function (...args) {
      return w.__blockIce ? Promise.resolve() : add.apply(this, args);
    };
  });
const unblockIce = (p: Page) =>
  p.evaluate(() => ((window as never as { __blockIce: boolean }).__blockIce = false));

const via = (p: Page) => p.getByTestId('via');

/** A file of `mb` megabytes of zeroes, handed to the file picker. */
const pick = (p: Page, name: string, mb: number) =>
  p.getByTestId('file-input').setInputFiles({
    name,
    mimeType: 'application/octet-stream',
    buffer: Buffer.alloc(mb * 1024 * 1024),
  });

const progress = (p: Page) =>
  p
    .getByRole('progressbar')
    .getAttribute('aria-valuenow', { timeout: 1000 })
    .then(Number, () => 0);

test('with no direct path the relay connects at once, and a file moves to direct mid-way', async ({
  browser,
  browserName,
}) => {
  // Firefox puts its candidates inside the SDP itself, so blocking addIceCandidate can't stop it.
  test.skip(browserName !== 'chromium', 'blocking candidates only works where they trickle');
  const a = await page(browser);
  const b = await page(browser);
  const resumed: string[] = [];
  b.on('console', (m) => m.text().startsWith('bloop: resuming') && resumed.push(m.text()));
  for (const p of [a, b]) await blockIce(p);
  await b.goto((await createRoom(a)).href);
  await expect(cards(b)).toHaveCount(1, { timeout: 10_000 });
  await expect(cards(a)).toHaveCount(1);
  await expect(via(a)).toHaveText(/^(Relay|Slow route)$/);

  await pick(a, 'moving.bin', 40);
  await b.getByRole('button', { name: 'Pause' }).click();
  for (const p of [a, b]) await unblockIce(p);
  await expect(via(a)).toHaveText(/^(Nearby|Direct)$/, { timeout: 40_000 });
  await expect(via(b)).toHaveText(/^(Nearby|Direct)$/);
  await b.getByRole('button', { name: 'Resume' }).click();
  await expect(b.getByTestId('save')).toBeVisible({ timeout: 60_000 });
  expect(resumed.length).toBeGreaterThan(0);
});

test('a relay route offers Boost speed, which opens over the room without leaving it', async ({
  browser,
  browserName,
}) => {
  test.skip(browserName !== 'chromium', 'blocking candidates only works where they trickle');
  const a = await page(browser);
  const b = await page(browser);
  for (const p of [a, b]) await blockIce(p);
  await b.goto((await createRoom(a)).href);
  await expect(cards(a)).toHaveCount(1, { timeout: 10_000 });
  await expect(via(a)).toHaveText(/^(Relay|Slow route)$/);
  await via(a).click();
  await a.getByTestId('boost-speed').click();
  const dialog = a.getByTestId('boost-dialog');
  // A browser can't serve the page itself: it says where Boost lives.
  await expect(dialog).toContainText('Boost needs the bloop app on a computer');
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(dialog).toHaveCount(0);
  await expect(cards(a)).toHaveCount(1);
  await expect(cards(b)).toHaveCount(1);
});

test('when the direct link drops mid-file, the relay carries on without reconnecting', async ({
  browser,
}) => {
  const a = await page(browser);
  const b = await page(browser);
  await b.goto((await createRoom(a)).href);
  await expect(via(a)).toHaveText(/^(Nearby|Direct)$/);
  await expect(via(b)).toHaveText(/^(Nearby|Direct)$/);

  await pick(a, 'fallback.bin', 40);
  await expect.poll(() => progress(b), { intervals: [20] }).toBeGreaterThan(0);
  await a.evaluate(() => (window as never as { __bloop: { cutDirect(): void } }).__bloop.cutDirect());
  await expect(via(a)).toHaveText(/^(Relay|Slow route)$/);
  await expect(via(b)).toHaveText(/^(Relay|Slow route)$/);
  await expect(b.getByTestId('save')).toBeVisible({ timeout: 90_000 });
  await expect(cards(a)).toHaveCount(1);
  await expect(cards(b)).toHaveCount(1);
});

test('an unreachable server is said plainly, and Retry recovers', async ({ browser }) => {
  const a = await page(browser);
  let down = true;
  // The signaling route: the suite's Nostr relay.
  await a.routeWebSocket(/^ws:\/\/127\.0\.0\.1:\d+\/?$/, (ws) => {
    if (down) void ws.close();
    else ws.connectToServer();
  });
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  const notice = a.getByTestId('server-unreachable');
  await expect(notice).toContainText('Can’t reach the bloop server', { timeout: 30_000 });
  await expect(notice).toContainText('hotspot');
  down = false;
  await notice.getByRole('button', { name: 'Retry' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
});
