// Accept rules (item 98, owner decision): "Ask me before receiving files" is on for everyone except your own
// linked devices; "Always accept from <name>" lets one person's files in without asking and is remembered;
// files queued for a saved person (item 91) follow the same rules.
import { randomBytes } from 'node:crypto';
import { expect, test, type Browser, type BrowserContext, type Page } from '@playwright/test';

// The real default for accepting files: the suite's "askFirst off" is not set here.
const DEFAULTS = {
  cookies: [],
  origins: [
    {
      origin: `http://localhost:${process.env.E2E_WEB_PORT ?? '5173'}`,
      localStorage: [
        { name: 'bloop-test-autoallow', value: '1' },
        { name: 'bloop-pref:onboarded', value: 'true' },
      ],
    },
  ],
};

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
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, storageState: DEFAULTS });
  open.push(ctx);
  await ctx.addInitScript((n) => {
    if (!localStorage.getItem('bloop-pref:userName')) localStorage.setItem('bloop-pref:userName', JSON.stringify(n));
  }, name);
  return { ctx, page: await ctx.newPage() };
}

async function room(a: Page, ...others: Page[]) {
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  for (const o of others) await o.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(others.length);
  return a.url();
}

const send = (from: Page, name: string) =>
  from
    .getByTestId('file-input')
    .setInputFiles({ name, mimeType: 'application/octet-stream', buffer: randomBytes(200 * 1024) });

const fileCard = (to: Page, name: string) => to.getByTestId('inbox-file').filter({ hasText: name });

/** The file arrives whole (Save shows only once its hash matched) and was never asked about. */
async function arrivesUnasked(to: Page, name: string) {
  const card = fileCard(to, name);
  await expect(card.getByTestId('save')).toBeVisible({ timeout: 60_000 });
  await expect(card.getByTestId('accept-file')).toHaveCount(0);
}

test('an unknown person needs Accept; "Always accept" lets later files in and is remembered', async ({
  browser,
}) => {
  const sam = await device(browser, 'Sam');
  const bea = await device(browser, 'Bea');
  const url = await room(sam.page, bea.page);

  await send(sam.page, 'first.bin');
  const first = fileCard(bea.page, 'first.bin');
  await expect(first.getByTestId('accept-file')).toBeVisible();
  // Nothing moves while it waits.
  await bea.page.waitForTimeout(1000);
  await expect(first.getByTestId('save')).toHaveCount(0);
  await expect(first.getByTestId('speed')).toHaveCount(0);

  await first.getByRole('button', { name: 'Always accept from Sam' }).click();
  await expect(first.getByTestId('save')).toBeVisible({ timeout: 60_000 });

  await send(sam.page, 'second.bin');
  await arrivesUnasked(bea.page, 'second.bin');

  // Remembered on Bea's device: she closes the tab and comes back in a new one (a new page load), and
  // Sam's files still come in by themselves.
  await bea.page.close();
  await expect(sam.page.getByTestId('person-card')).toHaveCount(0);
  const back = await bea.ctx.newPage();
  await back.goto(url);
  await expect(back.getByTestId('person-card')).toHaveCount(1);
  await send(sam.page, 'third.bin');
  await arrivesUnasked(back, 'third.bin');

  // My people shows it, and it can be switched off there; that is remembered too.
  await back.goto('/people');
  const always = back.getByRole('button', { name: 'Always accept files from Sam' });
  await expect(always).toHaveAttribute('aria-pressed', 'true');
  await always.click();
  await expect(always).toHaveAttribute('aria-pressed', 'false');
  await back.reload();
  await expect(always).toHaveAttribute('aria-pressed', 'false');
});

test('a file from your own linked device arrives without asking', async ({ browser }) => {
  const a = await device(browser, 'Sam');
  const b = await device(browser, 'Sam');
  await room(a.page, b.page);

  await a.page.getByRole('button', { name: 'Link my device' }).click();
  const code = (await a.page.getByTestId('link-code').textContent())!.trim();
  await b.page.getByRole('button', { name: 'Link my device' }).click();
  await b.page.getByRole('button', { name: 'Enter a code' }).click();
  await b.page.getByLabel('Code from your other device').fill(code);
  await b.page.getByRole('button', { name: 'Link', exact: true }).click();
  await expect(a.page.getByTestId('person-card').getByText('You').first()).toBeVisible();
  await expect(b.page.getByTestId('person-card').getByText('You').first()).toBeVisible();
  // Saved on both sides as your own device.
  await expect
    .poll(() => b.page.evaluate(async () => (await import('/src/lib/contacts.ts')).listContacts().then((c) => c.map((x) => x.source))))
    .toEqual(['linked']);

  await send(a.page, 'mine.bin');
  await arrivesUnasked(b.page, 'mine.bin');
});

test('files queued for a saved person follow the same rules when they arrive', async ({ browser }) => {
  const sam = await device(browser, 'Sam');
  const bea = await device(browser, 'Bea');
  const cy = await device(browser, 'Cy');
  const url = await room(sam.page, bea.page, cy.page);
  await sam.page.getByRole('button', { name: 'More for Bea' }).click();
  await sam.page.getByRole('menuitem', { name: 'Save to my people' }).click();
  await bea.page.close();
  await expect(sam.page.getByTestId('person-card')).toHaveCount(1);

  await sam.page.getByTestId('recipient-later').filter({ hasText: 'Bea' }).click();
  await send(sam.page, 'queued.bin');
  await expect(sam.page.getByTestId('parcel').filter({ hasText: 'queued.bin' })).toHaveCount(1);

  // Bea comes back: Sam is not her linked device and not always accepted, so she is asked first.
  const back = await bea.ctx.newPage();
  await back.goto(url);
  const card = fileCard(back, 'queued.bin');
  await expect(card.getByTestId('accept-file')).toBeVisible({ timeout: 60_000 });
  await back.waitForTimeout(1000);
  await expect(card.getByTestId('save')).toHaveCount(0);
  // Still waiting on Sam's side until she answers.
  await expect(sam.page.getByTestId('parcel').filter({ hasText: 'queued.bin' })).toHaveCount(1);
  await card.getByTestId('accept-file').click();
  await expect(card.getByTestId('save')).toBeVisible({ timeout: 60_000 });
  await expect(sam.page.getByTestId('parcel')).toHaveCount(0, { timeout: 30_000 });
});
