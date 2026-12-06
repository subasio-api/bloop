import { expect, test, type Browser, type Locator, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

// Playwright's WebKit build on Windows has no WebRTC, so nobody can connect there.
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser, viewport = { width: 1200, height: 900 }) {
  const ctx = await browser.newContext({ viewport });
  open.push(ctx);
  return ctx.newPage();
}

/** `a` hosts a room that `b` and `c` join; a sees both as orbs. */
async function room(browser: Browser) {
  const a = await device(browser);
  const b = await device(browser);
  const c = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  await b.goto(a.url());
  await c.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(2);
  return { a, b, c };
}

const orbs = (p: Page) => p.getByTestId('person-card');
const button = (card: Locator) => card.getByRole('button', { name: /Tap to/ });

async function centre(l: Locator) {
  const box = (await l.boundingBox())!;
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

/** Drags with real mouse moves, optionally resting on the target before letting go. */
async function drag(p: Page, from: Locator, to: { x: number; y: number }, restMs = 0) {
  const s = await centre(from);
  await p.mouse.move(s.x, s.y);
  await p.mouse.down();
  await p.mouse.move(s.x + 12, s.y + 12, { steps: 4 });
  await p.mouse.move(to.x, to.y, { steps: 12 });
  if (restMs) await p.waitForTimeout(restMs);
  await p.mouse.up();
}

async function name(p: Page, card: Locator, to: string) {
  await card.getByRole('button', { name: /^More for/ }).click();
  await p.getByRole('menuitem', { name: 'Rename' }).click();
  await p.getByLabel('New name').fill(to);
  await p.getByLabel('New name').press('Enter');
  await expect(p.locator(`[data-testid="person-card"][data-name="${to}"]`)).toHaveCount(1);
}

test('an orb dragged to the front row stays there after a reload and rejoin', async ({ browser }) => {
  const { a } = await room(browser);
  await name(a, orbs(a).first(), 'Bee');
  const bee = a.locator('[data-name="Bee"]');
  await expect(bee).toHaveAttribute('data-ring', '1');

  // Closer to you than the middle ring: the front row.
  const you = await centre(a.getByTestId('you-orb').locator('svg').first());
  await drag(a, button(bee), { x: you.x + 70, y: you.y - 120 });
  await expect(bee).toHaveAttribute('data-ring', '0');
  await expect(orbs(a)).toHaveCount(2);

  await a.reload();
  await expect(orbs(a)).toHaveCount(2);
  await expect(a.locator('[data-name="Bee"]')).toHaveAttribute('data-ring', '0');

  // Tidy up puts everyone back in their default places.
  await a.getByRole('button', { name: 'Tidy up' }).click();
  await expect(a.locator('[data-name="Bee"]')).toHaveAttribute('data-ring', '1');
});

test('dragging further back moves an orb to the outer ring', async ({ browser }) => {
  const { a } = await room(browser);
  await name(a, orbs(a).first(), 'Bee');
  const scene = (await a.getByTestId('scene').boundingBox())!;
  await drag(a, button(a.locator('[data-name="Bee"]')), {
    x: scene.x + scene.width / 2 + 40,
    y: scene.y + 50,
  });
  await expect(a.locator('[data-name="Bee"]')).toHaveAttribute('data-ring', '2');
});

test('tapping an orb picks or unpicks it as a send target', async ({ browser }) => {
  const { a } = await room(browser);
  const first = button(orbs(a).first());
  await expect(first).toHaveAttribute('aria-pressed', 'true');
  await first.click();
  await expect(first).toHaveAttribute('aria-pressed', 'false');
  await expect(a.getByRole('button', { name: 'Send', exact: true })).toBeDisabled();
  await first.click();
  await expect(first).toHaveAttribute('aria-pressed', 'true');
  await a.getByRole('button', { name: 'Clear' }).click();
  await expect(button(orbs(a).nth(1))).toHaveAttribute('aria-pressed', 'false');
  await a.getByRole('button', { name: 'Select all' }).click();
  await expect(button(orbs(a).nth(1))).toHaveAttribute('aria-pressed', 'true');
});

test('holding one orb over another merges them; passing over does not', async ({ browser }) => {
  const { a } = await room(browser);
  const [one, two] = [orbs(a).nth(0), orbs(a).nth(1)];
  const target = await centre(button(two));

  // Straight past without resting: only a move.
  await drag(a, button(one), target);
  await expect(orbs(a)).toHaveCount(2);
  await a.waitForTimeout(600); // let the orbs finish sliding to their new places

  const moved = orbs(a).filter({ hasNot: a.locator('[data-never]') });
  const src = moved.nth(0);
  const dst = await centre(button(moved.nth(1)));
  await drag(a, button(src), dst, 600);
  await expect(orbs(a)).toHaveCount(1);
  await expect(orbs(a).first().getByRole('button', { name: /devices of/ })).toBeVisible();
});
