// A 1-on-1 with a saved person (item 92): no room code to share. Both devices make the same private room code
// from the secret only they share; the lower identity key makes the room, the other joins and waits however long
// it takes; only the other side is let in. Files sent while the other is away wait, then arrive and verify.
// What reaches the relays holds no names, keys, filenames or the room's secret.
import { randomBytes } from 'node:crypto';
import { expect, test, type Browser, type BrowserContext, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

// Long, unusual names: a short one could turn up in base64 ciphertext by chance.
const NAMES = ['Samwiseton', 'Beatrixine'];
const FILE = 'quiet-harbour-notes.bin';

interface Device {
  name: string;
  ctx: BrowserContext;
  page: Page;
  key: string;
}

type Bloop = { __bloop: { id: { key: string }; code: { password: string } } };

/** Every frame a page sends on any WebSocket: Nostr and iroh relays alike. */
const watch = (page: Page, frames: string[]) => {
  page.on('websocket', (ws) => ws.on('framesent', (f) => frames.push(String(f.payload))));
  return page;
};

async function device(browser: Browser, name: string, frames: string[]) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  open.push(ctx);
  await ctx.addInitScript((n) => {
    if (!localStorage.getItem('bloop-pref:userName')) localStorage.setItem('bloop-pref:userName', JSON.stringify(n));
  }, name);
  return { name, ctx, page: watch(await ctx.newPage(), frames), key: '' };
}

/** They met once in an ordinary room and each saved the other. */
async function saveEachOther(a: Device, b: Device) {
  await a.page.goto('/');
  await a.page.getByRole('button', { name: 'Create Room' }).click();
  await b.page.goto(a.page.url());
  for (const d of [a, b]) {
    const page = d.page;
    await expect(page.getByTestId('person-card')).toHaveCount(1);
    await page.getByRole('button', { name: /^More for / }).click();
    await page.getByRole('menuitem', { name: 'Save to my people' }).click();
    await page.getByRole('button', { name: /^More for / }).click();
    await expect(page.getByRole('menuitem', { name: 'In my people' })).toBeVisible();
    await page.keyboard.press('Escape');
    d.key = await page.evaluate(() => (window as unknown as Bloop).__bloop.id.key);
  }
}

async function openWith(page: Page, name: string) {
  await page.goto('/people');
  await page.getByRole('button', { name: `1-on-1 with ${name}` }).click();
  await expect(page.getByTestId('one-on-one-title')).toHaveText(`1-on-1 with ${name}`);
}

const secretOf = (page: Page) => page.evaluate(() => (window as unknown as Bloop).__bloop.code.password);

for (const first of ['maker', 'joiner'] as const) {
  test(`1-on-1, the room's ${first} first: no code, files wait for the other, relays learn nothing`, async ({
    browser,
  }) => {
    const frames: string[] = [];
    const [x, y] = [await device(browser, NAMES[0], frames), await device(browser, NAMES[1], frames)];
    await saveEachOther(x, y);
    // The lower key makes the room: pick who opens first so both orders are covered.
    const maker = x.key < y.key ? x : y;
    const [early, late] = first === 'maker' ? [maker, maker === x ? y : x] : [maker === x ? y : x, maker];
    await late.page.close();

    // From here on, only the 1-on-1 is on the wire.
    frames.length = 0;
    const sender = early.page;
    await openWith(sender, late.name);
    await expect(sender.getByTestId('one-on-one-waiting')).toBeVisible();
    // No code anywhere: not on screen, not in the address bar.
    await expect(sender.getByTestId('room-code')).toHaveCount(0);
    expect(new URL(sender.url()).pathname).toBe('/with');
    expect(new URL(sender.url()).hash).toBe('');
    const secret = await secretOf(sender);

    // They aren't here: the file waits for them, survives a reload, and no "no such room" ever shows.
    await expect(sender.getByTestId('recipient-later')).toHaveAttribute('aria-pressed', 'true');
    await sender
      .getByTestId('file-input')
      .setInputFiles({ name: FILE, mimeType: 'application/octet-stream', buffer: randomBytes(200 * 1024) });
    await expect(sender.getByTestId('parcel').filter({ hasText: FILE })).toHaveCount(1);
    await sender.reload();
    await expect(sender.getByTestId('one-on-one-title')).toBeVisible();
    await expect(sender.getByTestId('parcel').filter({ hasText: FILE })).toHaveCount(1);
    await sender.waitForTimeout(13_000); // past the time a plain joiner is told there is no room
    await expect(sender.getByTestId('one-on-one-waiting')).toBeVisible();

    // Before they open it, their My people says you are waiting for them (the knock in your presence record).
    const back = watch(await late.ctx.newPage(), frames);
    await back.goto('/people');
    await expect(back.getByTestId('knocking')).toHaveText('Waiting for you in your 1-on-1', { timeout: 30_000 });
    // The other opens the 1-on-1: they meet with no Allow step, and the file arrives whole.
    await openWith(back, early.name);
    await expect(back.getByTestId('person-card')).toHaveCount(1, { timeout: 30_000 });
    await expect(sender.getByTestId('person-card')).toHaveCount(1);
    await expect(back.getByTestId('save')).toHaveCount(1, { timeout: 60_000 });
    await expect(back.getByText(FILE).first()).toBeVisible();
    await expect(sender.getByTestId('parcel')).toHaveCount(0, { timeout: 30_000 });
    // The same room on both sides, made apart.
    expect(await secretOf(back)).toBe(secret);

    const seen = frames.join('\n');
    expect(seen.length).toBeGreaterThan(0);
    for (const s of [...NAMES, FILE, secret, x.key, y.key]) expect(seen).not.toContain(s);
  });
}

test('opening a 1-on-1 with someone not saved here says so', async ({ browser }) => {
  const { page } = await device(browser, NAMES[0], []);
  await page.goto('/');
  await page.evaluate(() => history.pushState({ with: 'ab'.repeat(32) }, '', '/with'));
  await page.reload();
  await expect(page.getByTestId('one-on-one-missing')).toContainText('not saved');
});
