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

/** The middle of an element once it has stopped moving (desks slide and walk in for a moment). */
async function centre(l: Locator) {
  let box = (await l.boundingBox())!;
  for (let i = 0; i < 20; i++) {
    await l.page().waitForTimeout(150);
    const next = (await l.boundingBox())!;
    const still = Math.abs(next.x - box.x) < 0.5 && Math.abs(next.y - box.y) < 0.5;
    box = next;
    if (still) break;
  }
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

const cellOf = async (l: Locator) => ({
  c: Number(await l.getAttribute('data-col')),
  r: Number(await l.getAttribute('data-row')),
});

test('a desk dragged elsewhere snaps to the grid and stays there after a reload; Tidy up resets it', async ({
  browser,
}) => {
  const { a } = await room(browser);
  await name(a, orbs(a).first(), 'Bee');
  const bee = a.locator('[data-name="Bee"]');
  const home = await cellOf(bee);
  const seats = [home, await cellOf(a.locator('[data-testid="person-card"]:not([data-name="Bee"])'))];

  // To the empty top-left of the room.
  const scene = (await a.getByTestId('scene').boundingBox())!;
  await drag(a, button(bee), { x: scene.x + 130, y: scene.y + 120 });
  await expect.poll(() => cellOf(bee)).not.toEqual(home);
  const moved = await cellOf(bee);
  expect(moved.r).toBeLessThan(home.r);
  await expect(orbs(a)).toHaveCount(2);

  await a.reload();
  await expect(orbs(a)).toHaveCount(2);
  await expect.poll(() => cellOf(a.locator('[data-name="Bee"]'))).toEqual(moved);

  await a.getByRole('button', { name: 'Tidy up' }).click();
  // Back on one of the two default seats (which one depends on who is listed first).
  await expect
    .poll(async () => {
      const now = await cellOf(a.locator('[data-name="Bee"]'));
      return seats.some((s) => s.c === now.c && s.r === now.r);
    })
    .toBe(true);
});

test('desks never overlap, even when one is dropped on another without resting', async ({ browser }) => {
  const { a } = await room(browser);
  const [one, two] = [orbs(a).nth(0), orbs(a).nth(1)];
  await drag(a, button(one), await centre(button(two)));
  await a.waitForTimeout(500);
  const p = await cellOf(orbs(a).nth(0));
  const q = await cellOf(orbs(a).nth(1));
  expect(Math.abs(p.c - q.c) >= 3 || Math.abs(p.r - q.r) >= 2).toBe(true);
  // Nobody sits on your desk either.
  const you = (await a.getByTestId('you-orb').boundingBox())!;
  for (const card of [orbs(a).nth(0), orbs(a).nth(1)]) {
    const box = (await card.boundingBox())!;
    const apart = box.x + box.width <= you.x + 1 || box.x >= you.x + you.width - 1 || box.y + box.height <= you.y + 1 || box.y >= you.y + you.height - 1;
    expect(apart).toBe(true);
  }
});

test('the room shows each person at a desk, with their devices on it and a wall with a door', async ({
  browser,
}) => {
  const { a } = await room(browser);
  await expect(a.getByTestId('floor')).toBeAttached();
  await expect(a.getByTestId('desk-device')).toHaveCount(2);
  await expect(a.getByTestId('cable')).toHaveCount(2);
  const you = (await a.getByTestId('you-orb').boundingBox())!;
  const scene = (await a.getByTestId('scene').boundingBox())!;
  // You are at the bottom centre.
  expect(Math.abs(you.x + you.width / 2 - (scene.x + scene.width / 2))).toBeLessThan(40);
  expect(you.y).toBeGreaterThan(scene.y + scene.height / 2);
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

test('dragging a device onto another desk merges it; dragging it onto the floor splits it off', async ({
  browser,
}) => {
  const { a } = await room(browser);
  const [one, two] = [orbs(a).nth(0), orbs(a).nth(1)];
  await drag(a, one.getByTestId('desk-device'), await centre(button(two)));
  await expect(orbs(a)).toHaveCount(1);
  await expect(orbs(a).first().getByTestId('desk-device')).toHaveCount(2);
  await expect(orbs(a).first().getByRole('button', { name: /devices of/ })).toBeVisible();

  // Out onto the empty floor, away from every desk.
  const scene = (await a.getByTestId('scene').boundingBox())!;
  await drag(a, orbs(a).first().getByTestId('desk-device').first(), {
    x: scene.x + 90,
    y: scene.y + scene.height * 0.45,
  });
  await expect(orbs(a)).toHaveCount(2);
  await expect(a.getByTestId('desk-device')).toHaveCount(2);
});

test('Bring closer and Move to back move a desk to the nearest free spot', async ({ browser }) => {
  const { a } = await room(browser);
  const card = orbs(a).first();
  await card.getByRole('button', { name: /^More for/ }).click();
  await a.getByRole('menuitem', { name: 'Move to back' }).click();
  await expect.poll(async () => (await cellOf(card)).r).toBe(1);
  await card.getByRole('button', { name: /^More for/ }).click();
  await a.getByRole('menuitem', { name: 'Bring closer' }).click();
  await expect.poll(async () => (await cellOf(card)).r).toBeGreaterThan(1);
});
