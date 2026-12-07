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

const wall = (p: Page) => p.getByTestId('decor-wall');
const stickers = (p: Page) => p.getByTestId('sticker');

test('the host picks a wallpaper, ring colour and a sticker; the guest sees them; none of it touches the server', async ({
  browser,
}) => {
  const { a, b, frames } = await room(browser);
  // A guest only gets the "reduce" switch, never the editing tools.
  await b.getByRole('button', { name: 'Decorate' }).click();
  await expect(b.getByRole('button', { name: 'Wallpaper: Ocean' })).toHaveCount(0);
  await expect(b.getByLabel('Reduce decorations')).toBeVisible();
  await b.getByRole('button', { name: 'Done' }).click();

  await a.getByRole('button', { name: 'Decorate' }).click();
  await a.getByTestId('decor-extras').locator('summary').click();
  await a.getByRole('button', { name: 'Wallpaper: Ocean' }).click();
  await a.getByRole('button', { name: 'Ring colour: pink' }).click();
  await a.getByRole('button', { name: 'Add Trophy' }).click();
  await expect(wall(a)).toHaveAttribute('data-wall', 'ocean');
  await expect(stickers(a)).toHaveCount(1);

  await expect(wall(b)).toHaveAttribute('data-wall', 'ocean');
  await expect(stickers(b)).toHaveCount(1);
  await expect(stickers(b)).toHaveAttribute('data-kind', 'trophy');
  await expect(b.getByTestId('scene')).toHaveAttribute('data-ring-color', 'pink');

  // The room's look went peer to peer only.
  const seen = frames.join('\n');
  for (const word of ['decor', 'ocean', 'trophy', 'stickers', 'wall'])
    expect(seen).not.toContain(word);
});

test('the host can resize, turn, drag and delete a sticker, and the guest follows', async ({
  browser,
}) => {
  const { a, b } = await room(browser);
  await a.getByRole('button', { name: 'Decorate' }).click();
  await a.getByTestId('decor-extras').locator('summary').click();
  await a.getByRole('button', { name: 'Add Lamp' }).click();
  const s = stickers(a).first();
  const size = Number(await s.getAttribute('data-size'));
  await a.getByRole('button', { name: 'Bigger' }).click();
  await a.getByRole('button', { name: 'Turn right' }).click();
  await expect(s).toHaveAttribute('data-rot', '15');
  expect(Number(await s.getAttribute('data-size'))).toBeGreaterThan(size);
  await expect(stickers(b).first()).toHaveAttribute('data-rot', '15');

  const before = Number(await s.getAttribute('data-x'));
  await s.scrollIntoViewIfNeeded(); // the taller editor panel scrolls the room off screen
  const box = (await s.boundingBox())!;
  await a.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await a.mouse.down();
  await a.mouse.move(box.x + box.width / 2 + 160, box.y + box.height / 2 + 40, { steps: 8 });
  await a.mouse.up();
  await expect.poll(async () => Number(await s.getAttribute('data-x'))).toBeGreaterThan(before + 0.05);
  const moved = await s.getAttribute('data-x');
  await expect(stickers(b).first()).toHaveAttribute('data-x', moved!);

  await a.getByRole('button', { name: 'Delete sticker' }).click();
  await expect(stickers(a)).toHaveCount(0);
  await expect(stickers(b)).toHaveCount(0);
});

test('the host’s decor survives a reload and reaches the guest again', async ({ browser }) => {
  const { a, b } = await room(browser);
  await a.getByRole('button', { name: 'Decorate' }).click();
  await a.getByTestId('decor-extras').locator('summary').click();
  await a.getByRole('button', { name: 'Wallpaper: Neon grid' }).click();
  await a.getByRole('button', { name: 'Add Cactus' }).click();
  await expect(wall(b)).toHaveAttribute('data-wall', 'neon');

  await a.reload();
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(wall(a)).toHaveAttribute('data-wall', 'neon');
  await expect(stickers(a)).toHaveCount(1);
  await expect(wall(b)).toHaveAttribute('data-wall', 'neon');
  await expect(stickers(b)).toHaveCount(1);
});

test('a sticker never blocks taps on an orb, and "reduce decorations" hides stickers', async ({
  browser,
}) => {
  const { a, b } = await room(browser);
  // A lone device is always picked, so a second one is needed to see a tap unpick someone.
  const extra = await browser.newContext({ viewport: { width: 1200, height: 1000 } });
  open.push(extra);
  await (await extra.newPage()).goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(2);
  await a.getByRole('button', { name: 'Decorate' }).click();
  await a.getByTestId('decor-extras').locator('summary').click();
  await a.getByRole('button', { name: 'Add Rug' }).click();
  await a.getByRole('button', { name: 'Bigger' }).click();
  await a.getByRole('button', { name: 'Bigger' }).click();

  // Park the sticker right on top of the orb, then tap the orb through it.
  const orb = a.getByTestId('person-card').getByRole('button', { name: /Tap to/ }).first();
  await a.getByTestId('scene').scrollIntoViewIfNeeded();
  const o = (await orb.boundingBox())!;
  const s = stickers(a).first();
  const sb = (await s.boundingBox())!;
  await a.mouse.move(sb.x + sb.width / 2, sb.y + sb.height / 2);
  await a.mouse.down();
  await a.mouse.move(o.x + o.width / 2 + 2, o.y + o.height / 2 + 2, { steps: 10 });
  await a.mouse.up();
  const after = (await s.boundingBox())!;
  expect(Math.abs(after.x + after.width / 2 - (o.x + o.width / 2))).toBeLessThan(40);

  await expect(orb).toHaveAttribute('aria-pressed', 'true');
  await orb.click();
  await expect(orb).toHaveAttribute('aria-pressed', 'false');
  await a.getByRole('button', { name: 'Done' }).click();
  await orb.click();
  await expect(orb).toHaveAttribute('aria-pressed', 'true');

  // The guest can turn decorations down for themselves.
  await expect(stickers(b)).toHaveCount(1);
  await b.getByRole('button', { name: 'Decorate' }).click();
  await b.getByLabel('Reduce decorations').check();
  await expect(stickers(b)).toHaveCount(0);
  await expect(stickers(a)).toHaveCount(1);
});

test('desktop and phone screenshots of a decorated room', async ({ browser }, info) => {
  test.skip(info.project.name !== 'chromium', 'screenshots come from one browser');
  const { a } = await room(browser);
  await a.getByRole('button', { name: 'Decorate' }).click();
  await a.getByTestId('decor-extras').locator('summary').click();
  await a.getByRole('button', { name: 'Wallpaper: Retro arcade' }).click();
  for (const k of ['Neon sign', 'Plant', 'Beanbag', 'Disco ball'])
    await a.getByRole('button', { name: `Add ${k}` }).click();
  await a.getByRole('button', { name: 'Done' }).click();
  await a.screenshot({ path: test.info().outputPath('decor-desktop.png') });
});
