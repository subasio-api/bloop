import { expect, test, type Browser, type Locator, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

/** `a` hosts; `b` and `c` join. `frames` is everything `a` sent or got through the server. */
async function room(browser: Browser) {
  const frames: string[] = [];
  const pages: Page[] = [];
  for (let i = 0; i < 3; i++) {
    const ctx = await browser.newContext({ viewport: { width: 1200, height: 900 } });
    open.push(ctx);
    pages.push(await ctx.newPage());
  }
  const [a, b, c] = pages;
  a.on('websocket', (ws) => {
    ws.on('framesent', (f) => frames.push(String(f.payload)));
    ws.on('framereceived', (f) => frames.push(String(f.payload)));
  });
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  await b.goto(a.url());
  await c.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(2);
  return { a, b, c, frames };
}

type Spec = { name: string; text: string };

/** Fires real dragenter/dragover/drop events carrying one small text file at `target`. */
async function dropOn(target: Locator, file: Spec) {
  await target.evaluate((el, file) => {
    const dt = new DataTransfer();
    dt.items.add(new File([file.text], file.name, { type: 'text/plain' }));
    for (const type of ['dragenter', 'dragover', 'drop'])
      el.dispatchEvent(new DragEvent(type, { dataTransfer: dt, bubbles: true, cancelable: true }));
  }, file);
}

/** Fires a paste carrying one small file at the page body. */
async function paste(page: Page, file: Spec) {
  await page.evaluate((file) => {
    const dt = new DataTransfer();
    dt.items.add(new File([file.text], file.name, { type: 'text/plain' }));
    const ev = new ClipboardEvent('paste', { bubbles: true, cancelable: true });
    // Firefox empties the clipboardData of a constructed event; attach ours instead.
    Object.defineProperty(ev, 'clipboardData', { value: dt });
    document.body.dispatchEvent(ev);
  }, file);
}

const inbox = (p: Page, name: string) => p.getByTestId('inbox-file').filter({ hasText: name });

test('a file dropped on one orb goes only to that person', async ({ browser }) => {
  const { a, b, c, frames } = await room(browser);
  const orbs = a.getByTestId('person-card');
  const hit = { name: 'only-one.txt', text: 'for one person' };

  await dropOn(orbs.first().getByRole('button', { name: /Tap to/ }), hit);

  const got = await Promise.race([
    inbox(b, hit.name).waitFor({ timeout: 15_000 }).then(() => b),
    inbox(c, hit.name).waitFor({ timeout: 15_000 }).then(() => c),
  ]);
  const other = got === b ? c : b;
  await a.waitForTimeout(1500);
  await expect(inbox(other, hit.name)).toHaveCount(0);
  await expect(inbox(got, hit.name)).toHaveCount(1);

  // The second orb is the other device.
  await dropOn(orbs.nth(1).getByRole('button', { name: /Tap to/ }), { name: 'second.txt', text: 'x' });
  await expect(inbox(other, 'second.txt')).toHaveCount(1, { timeout: 15_000 });
  await expect(inbox(got, 'second.txt')).toHaveCount(0);
  expect(frames.join('\n')).not.toContain('only-one');
});

test('a file dropped anywhere goes to everyone picked, with an overlay', async ({ browser }) => {
  const { a, b, c, frames } = await room(browser);
  const file = { name: 'anywhere.txt', text: 'hello' };

  // The overlay shows while a file is over the window, and says who gets it.
  await a.evaluate(() => {
    const dt = new DataTransfer();
    dt.items.add(new File(['x'], 'x.txt'));
    window.dispatchEvent(new DragEvent('dragenter', { dataTransfer: dt, bubbles: true }));
  });
  await expect(a.getByTestId('drop-overlay')).toContainText('Drop to send to 2 selected');

  await dropOn(a.locator('main'), file);
  await expect(a.getByTestId('drop-overlay')).toHaveCount(0);
  await expect(inbox(b, file.name)).toHaveCount(1, { timeout: 15_000 });
  await expect(inbox(c, file.name)).toHaveCount(1, { timeout: 15_000 });
  expect(frames.join('\n')).not.toContain('anywhere');

  // Only the picked ones: clear everyone, and a drop just explains what to do.
  await a.getByRole('button', { name: 'Clear' }).click();
  await dropOn(a.locator('main'), { name: 'nobody.txt', text: 'x' });
  await expect(a.getByTestId('notice')).toContainText('Pick someone first');
  await a.waitForTimeout(800);
  await expect(inbox(b, 'nobody.txt')).toHaveCount(0);
});

test('paste anywhere waits three seconds with an Undo, then sends', async ({ browser }) => {
  const { a, b, c } = await room(browser);

  await paste(a, { name: 'undone.txt', text: 'no' });
  await expect(a.getByTestId('notice')).toContainText('Sending undone.txt to 2 devices');
  await a.getByRole('button', { name: 'Undo' }).click();
  await expect(a.getByTestId('notice')).toContainText('Nothing was sent');
  await a.waitForTimeout(3500);
  await expect(inbox(b, 'undone.txt')).toHaveCount(0);
  await expect(inbox(c, 'undone.txt')).toHaveCount(0);

  await paste(a, { name: 'kept.txt', text: 'yes' });
  await expect(a.getByTestId('notice')).toContainText('Sending kept.txt');
  await expect(inbox(b, 'kept.txt')).toHaveCount(1, { timeout: 20_000 });
  await expect(inbox(c, 'kept.txt')).toHaveCount(1, { timeout: 20_000 });
});
