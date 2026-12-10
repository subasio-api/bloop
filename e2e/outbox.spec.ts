// Files for a saved person who isn't in the room wait on the sender's device (item 91): they survive a reload
// and go, whole and verified, as soon as that person's device joins.
import { randomBytes } from 'node:crypto';
import { expect, test, type Browser, type BrowserContext, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

interface Device {
  ctx: BrowserContext;
  page: Page;
}

async function device(browser: Browser, name: string): Promise<Device> {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  open.push(ctx);
  await ctx.addInitScript((n) => {
    if (!localStorage.getItem('bloop-pref:userName')) localStorage.setItem('bloop-pref:userName', JSON.stringify(n));
  }, name);
  return { ctx, page: await ctx.newPage() };
}

/** Sam makes a room with Bea and Cy in it, saves Bea, and Bea closes her tab (her browser keeps her identity). */
async function beaAway(browser: Browser) {
  const sam = await device(browser, 'Sam');
  const bea = await device(browser, 'Bea');
  const cy = await device(browser, 'Cy');
  await sam.page.goto('/');
  await sam.page.getByRole('button', { name: 'Create Room' }).click();
  const room = sam.page.url();
  await bea.page.goto(room);
  await cy.page.goto(room);
  await expect(sam.page.getByTestId('person-card')).toHaveCount(2);
  await sam.page.getByRole('button', { name: 'More for Bea' }).click();
  await sam.page.getByRole('menuitem', { name: 'Save to my people' }).click();
  await bea.page.close();
  await expect(sam.page.getByTestId('person-card')).toHaveCount(1);
  return { sam: sam.page, bea, room };
}

test('files queued for a saved person who is away survive a reload and arrive when they join', async ({
  browser,
}) => {
  const { sam, bea, room } = await beaAway(browser);

  // Sam picks Bea (not here) and sends a file: it waits.
  await sam.getByTestId('recipient-later').filter({ hasText: 'Bea' }).click();
  await sam
    .getByTestId('file-input')
    .setInputFiles({ name: 'later.bin', mimeType: 'application/octet-stream', buffer: randomBytes(300 * 1024) });
  const parcel = sam.getByTestId('parcel').filter({ hasText: 'later.bin' });
  await expect(parcel).toHaveCount(1);
  await expect(parcel).toContainText('for Bea');

  // Sam reloads: it is still waiting.
  await sam.reload();
  await expect(sam.getByTestId('parcel').filter({ hasText: 'later.bin' })).toHaveCount(1);
  await expect(sam.getByTestId('person-card')).toHaveCount(1);

  // Bea comes back: the file arrives whole (Save shows only after its hash matched), and the waiting list empties.
  const back = await bea.ctx.newPage();
  await back.goto(room);
  await expect(back.getByTestId('save')).toHaveCount(1, { timeout: 60_000 });
  await expect(back.getByText('later.bin').first()).toBeVisible();
  await expect(sam.getByTestId('parcel')).toHaveCount(0, { timeout: 30_000 });
});

test('cancelling a waiting file removes it, and nothing goes when the person joins', async ({ browser }) => {
  const { sam, bea, room } = await beaAway(browser);

  await sam.getByTestId('recipient-later').filter({ hasText: 'Bea' }).click();
  await sam
    .getByTestId('file-input')
    .setInputFiles({ name: 'nope.bin', mimeType: 'application/octet-stream', buffer: randomBytes(50 * 1024) });
  await expect(sam.getByTestId('parcel')).toHaveCount(1);
  await sam.getByRole('button', { name: 'Cancel nope.bin' }).click();
  await expect(sam.getByTestId('parcel')).toHaveCount(0);

  const back = await bea.ctx.newPage();
  await back.goto(room);
  await expect(sam.getByTestId('person-card'), 'Bea is back').toHaveCount(2, { timeout: 30_000 });
  await expect(back.getByTestId('save')).toHaveCount(0);
});
