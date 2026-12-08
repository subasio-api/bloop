import { expect, test, type Browser, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

/** `a` hosts, `b` joins. `frames` is everything `a` sent or got through the server. */
async function room(browser: Browser) {
  const frames: string[] = [];
  const pages: Page[] = [];
  for (let i = 0; i < 2; i++) {
    const ctx = await browser.newContext({ viewport: { width: 1200, height: 1000 } });
    open.push(ctx);
    pages.push(await ctx.newPage());
  }
  const [a, b] = pages;
  a.on('websocket', (ws) => {
    ws.on('framesent', (f) => frames.push(String(f.payload)));
    ws.on('framereceived', (f) => frames.push(String(f.payload)));
  });
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  return { a, b, frames };
}

const furn = (p: Page) => p.getByTestId('furn');
const kind = (p: Page, k: string) => p.locator(`[data-testid="furn"][data-kind="${k}"]`);

test('furniture: starter room, add, drag on the grid, turn, delete, floor; guest follows; survives reload', async ({
  browser,
}) => {
  const { a, b, frames } = await room(browser);
  // A nice starter room without doing anything: rug, plant, lamp (for both).
  await expect(furn(a)).toHaveCount(3);
  await expect(furn(b)).toHaveCount(3);

  await a.getByRole('button', { name: 'Decorate' }).click();
  await a.getByRole('button', { name: 'Floor: Grass' }).click();
  await expect(a.getByTestId('floor')).toHaveAttribute('data-floor', 'grass');
  await expect(b.getByTestId('floor')).toHaveAttribute('data-floor', 'grass');

  await a.getByRole('button', { name: 'Place Tall plant' }).click();
  await expect(furn(a)).toHaveCount(4);
  await expect(furn(b)).toHaveCount(4);
  const plant = kind(a, 'tall-plant');
  const id = (await plant.getAttribute('data-id'))!;
  const c0 = Number(await plant.getAttribute('data-c'));
  const r0 = Number(await plant.getAttribute('data-r'));

  // Drag it two cells right and one down (away from the wall): it snaps to the grid.
  const sceneW = (await a.getByTestId('scene').boundingBox())!.width;
  const cell = sceneW / Math.max(6, Math.floor(sceneW / 64));
  await a.getByTestId('scene').scrollIntoViewIfNeeded(); // the editor panel scrolls the room away
  const box = (await plant.boundingBox())!;
  await a.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await a.mouse.down();
  await a.mouse.move(box.x + box.width / 2 + cell * 2, box.y + box.height / 2 + cell, { steps: 8 });
  await a.mouse.up();
  await expect(a.locator(`[data-id="${id}"]`)).toHaveAttribute('data-c', String(c0 + 2));
  await expect(a.locator(`[data-id="${id}"]`)).toHaveAttribute('data-r', String(r0 + 1));
  await expect(b.locator(`[data-id="${id}"]`)).toHaveAttribute('data-c', String(c0 + 2));

  // Rotating a couch turns it.
  await a.getByRole('button', { name: 'Place Couch' }).click();
  await expect(kind(a, 'couch')).toHaveAttribute('data-turn', '0');
  await a.getByRole('button', { name: 'Rotate furniture' }).click();
  await expect(kind(a, 'couch')).toHaveAttribute('data-turn', '1');
  await expect(kind(b, 'couch')).toHaveAttribute('data-turn', '1');

  await a.getByRole('button', { name: 'Delete furniture' }).click();
  await expect(kind(a, 'couch')).toHaveCount(0);
  await expect(kind(b, 'couch')).toHaveCount(0);

  await a.reload();
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(a.locator(`[data-id="${id}"]`)).toHaveAttribute('data-c', String(c0 + 2));
  await expect(a.getByTestId('floor')).toHaveAttribute('data-floor', 'grass');

  // Peer to peer only.
  const seen = frames.join('\n');
  for (const word of ['grass', 'couch', 'tall-plant']) expect(seen).not.toContain(word);
});

test('a rug never blocks taps, and a solid item dropped on a desk springs back', async ({
  browser,
}) => {
  const { a } = await room(browser);
  // A lone device is always picked, so a second one is needed to see a tap unpick someone.
  const extra = await browser.newContext({ viewport: { width: 1200, height: 1000 } });
  open.push(extra);
  await (await extra.newPage()).goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(2);
  await a.getByRole('button', { name: 'Decorate' }).click();
  const rug = kind(a, 'rug-rect').first();
  await expect(rug).toBeVisible();
  await a.getByRole('button', { name: 'Done' }).click();
  // Out of decorate mode furniture ignores the pointer, so people stay tappable.
  await expect(rug).toHaveCSS('pointer-events', 'none');
  const orb = a.getByTestId('person-card').getByRole('button', { name: /Tap to/ }).first();
  await expect(orb).toHaveAttribute('aria-pressed', 'true');
  await orb.click();
  await expect(orb).toHaveAttribute('aria-pressed', 'false');

  await a.getByRole('button', { name: 'Decorate' }).click();
  await a.getByRole('button', { name: 'Place Beanbag' }).click();
  const bean = kind(a, 'beanbag');
  const c0 = await bean.getAttribute('data-c');
  const r0 = await bean.getAttribute('data-r');
  await a.getByTestId('scene').scrollIntoViewIfNeeded();
  const desk = (await a.getByTestId('you-orb').boundingBox())!;
  const bb = (await bean.boundingBox())!;
  await a.mouse.move(bb.x + bb.width / 2, bb.y + bb.height / 2);
  await a.mouse.down();
  await a.mouse.move(desk.x + desk.width / 2, desk.y + desk.height / 2, { steps: 10 });
  await a.mouse.up();
  await expect(bean).toHaveAttribute('data-c', c0!);
  await expect(bean).toHaveAttribute('data-r', r0!);
});

test('tapping the game table opens the games', async ({ browser }) => {
  const { a } = await room(browser);
  await a.getByRole('button', { name: 'Decorate' }).click();
  await a.getByRole('button', { name: 'Place Game table' }).click();
  await expect(kind(a, 'game-table')).toHaveCount(1);
  await a.getByRole('button', { name: 'Done' }).click();
  const games = a.getByRole('button', { name: 'Games', exact: true });
  await expect(games).toHaveAttribute('aria-pressed', 'false');
  await a.getByRole('button', { name: 'Game table: open games' }).click();
  await expect(games).toHaveAttribute('aria-pressed', 'true');
});

test('if the furniture can’t be downloaded, the room still connects, just without it', async ({
  browser,
}) => {
  const pages: Page[] = [];
  for (let i = 0; i < 2; i++) {
    const ctx = await browser.newContext({ viewport: { width: 1200, height: 1000 } });
    open.push(ctx);
    pages.push(await ctx.newPage());
  }
  const [a, b] = pages;
  const errors: string[] = [];
  b.on('pageerror', (e) => errors.push(e.message));
  // As if the connection dropped while fetching it: the guest never gets the furniture's code.
  await b.context().route(/\/decor\/Furniture\.tsx|\/assets\/Furniture-[^/]*\.js/, (r) => r.abort());

  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  await b.goto(a.url());
  for (const p of [a, b]) {
    await expect(p.getByTestId('status')).toContainText('2 connected');
    await expect(p.getByTestId('person-card')).toHaveCount(1);
  }
  await expect(furn(a)).toHaveCount(3);
  await expect(furn(b)).toHaveCount(0);
  // Still a working room: a message gets across.
  await b.getByLabel('Chat message', { exact: true }).fill('still here');
  await b.getByRole('button', { name: 'Send chat message' }).click();
  await expect(a.getByTestId('chat-list')).toContainText('still here');
  expect(errors).toEqual([]);
});
