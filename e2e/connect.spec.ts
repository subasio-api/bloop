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
  const code = `${link.hash.slice(1).split('-')[0]}-${link.pathname.split('/')[2]}-${link.hash.slice(1).split('-')[1]}`;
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

test('a stuck connection explains itself after 20 s and Retry recovers', async ({
  browser,
  browserName,
}) => {
  // Firefox puts its candidates inside the SDP itself, so blocking addIceCandidate can't stall it.
  test.skip(browserName !== 'chromium', 'the stall trick only works where candidates trickle');
  test.setTimeout(90_000);
  const a = await page(browser);
  const b = await page(browser);
  // Both devices ignore the other's network candidates until the flag is cleared: no path can form.
  for (const p of [a, b])
    await p.addInitScript(() => {
      const w = window as unknown as { __blockIce: boolean };
      w.__blockIce = true;
      const add = RTCPeerConnection.prototype.addIceCandidate;
      RTCPeerConnection.prototype.addIceCandidate = function (...args) {
        return w.__blockIce ? Promise.resolve() : add.apply(this, args);
      };
    });
  const link = await createRoom(a);
  await b.goto(link.href);
  await expect(b.getByText(/Can’t reach this device/)).toBeVisible({ timeout: 40_000 });
  await expect(b.getByText(/phone hotspot/)).toBeVisible();
  for (const p of [a, b])
    await p.evaluate(() => ((window as never as { __blockIce: boolean }).__blockIce = false));
  await b.getByRole('button', { name: 'Retry' }).click();
  await expect(cards(b)).toHaveCount(1, { timeout: 30_000 });
  await expect(cards(a)).toHaveCount(1);
});
