import { expect, test, type Browser, type Page } from '@playwright/test';

// The door, as the host sees it: someone waiting stands there, and someone connecting is drawn
// there with a strand to your desk before their own desk takes over. Real join approval, no auto-allow.
const REAL = {
  cookies: [],
  origins: [
    {
      origin: `http://localhost:${process.env.E2E_WEB_PORT ?? '5173'}`,
      localStorage: [{ name: 'bloop-pref:onboarded', value: 'true' }],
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

async function device(browser: Browser) {
  const ctx = await browser.newContext({ viewport: { width: 1200, height: 900 }, storageState: REAL });
  open.push(ctx);
  return ctx.newPage();
}

/** Remembers whether a `testid` element was ever added to the page (it may only live for a moment). */
const watch = (p: Page, testid: string) =>
  p.evaluate((id) => {
    const w = window as unknown as Record<string, boolean>;
    w[`__saw_${id}`] = !!document.querySelector(`[data-testid="${id}"]`);
    new MutationObserver((records) => {
      for (const r of records)
        r.addedNodes.forEach((n) => {
          if (!(n instanceof Element)) return;
          if (n.getAttribute('data-testid') === id || n.querySelector(`[data-testid="${id}"]`))
            w[`__saw_${id}`] = true;
        });
    }).observe(document.body, { childList: true, subtree: true });
  }, testid);
const saw = (p: Page, testid: string) =>
  p.evaluate((id) => (window as unknown as Record<string, boolean>)[`__saw_${id}`], testid);

async function knock(browser: Browser) {
  const host = await device(browser);
  await host.goto('/');
  await host.getByRole('button', { name: 'Create Room' }).click();
  await expect(host.getByText('Waiting for someone to join')).toBeVisible();
  const guest = await device(browser);
  await watch(host, 'door-connecting');
  await guest.goto(host.url());
  return { host, guest };
}

test('someone waiting stands at the door in the room, then walks in to their desk', async ({
  browser,
}) => {
  const { host, guest } = await knock(browser);
  // The empty-room sign gives way to the room with a figure at the door.
  await expect(host.getByTestId('join-request')).toContainText('wants to join');
  const waiting = host.getByTestId('door-waiting');
  await expect(waiting).toHaveCount(1);
  await expect(host.getByTestId('scene')).toBeVisible();
  await expect(host.getByTestId('person-card')).toHaveCount(0);
  // The figure stands inside the room, near the door at the top left.
  const scene = (await host.getByTestId('scene').boundingBox())!;
  const at = (await waiting.boundingBox())!;
  expect(at.x).toBeGreaterThanOrEqual(scene.x);
  expect(at.x + at.width).toBeLessThanOrEqual(scene.x + scene.width * 0.4);
  expect(at.y).toBeLessThanOrEqual(scene.y + scene.height * 0.3);
  await expect(waiting).toHaveAccessibleName(/is waiting at the door/);

  await host.getByTestId('join-request').getByRole('button', { name: 'Allow' }).click();
  // Allowed: the door empties and a desk takes their place.
  await expect(host.getByTestId('person-card')).toHaveCount(1);
  await expect(guest.getByTestId('person-card')).toHaveCount(1);
  await expect(waiting).toHaveCount(0);
  // While they connected (before the door asked) they were drawn at the door, never as a separate card.
  expect(await saw(host, 'door-connecting')).toBe(true);
  await expect(host.getByTestId('door-connecting')).toHaveCount(0);
  await expect(host.getByText(/Connecting…|Checking the room code…/)).toHaveCount(0);
});

test('a refused newcomer leaves the door', async ({ browser }) => {
  const { host } = await knock(browser);
  await expect(host.getByTestId('door-waiting')).toHaveCount(1);
  await host.getByTestId('join-request').getByRole('button', { name: 'Deny' }).click();
  await expect(host.getByTestId('door-waiting')).toHaveCount(0);
  await expect(host.getByText('Waiting for someone to join')).toBeVisible();
});
