// A14: at most three screens on first launch, skippable, never again, replayable from About.
import { expect, test, type Browser, type BrowserContextOptions } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

/** A device that has never opened bloop: the config's default storage state is replaced. */
async function fresh(browser: Browser, options: BrowserContextOptions = {}) {
  const ctx = await browser.newContext({ storageState: { cookies: [], origins: [] }, ...options });
  open.push(ctx);
  return ctx.newPage();
}

const IPHONE =
  'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1';

test('shows once, in three screens, and the name lands on your desk', async ({ browser }, info) => {
  const page = await fresh(browser);
  await page.goto('/');
  const intro = page.getByTestId('onboarding');
  await expect(intro).toContainText('Choose files');
  await expect(intro).toContainText('Step 1 of 3');
  await page.screenshot({ path: info.outputPath('onboarding-1.png') });
  await intro.getByRole('button', { name: 'Next' }).click();
  await expect(intro).toContainText('End-to-end encrypted');
  await page.screenshot({ path: info.outputPath('onboarding-2.png') });
  await intro.getByRole('button', { name: 'Next' }).click();
  await expect(intro).toContainText('Step 3 of 3');
  // Not an iPhone: no Home Screen hint, no permission button.
  await expect(intro).not.toContainText('Home Screen');
  await expect(intro.getByRole('button', { name: 'Allow notifications' })).toHaveCount(0);
  await intro.getByLabel('Your name').fill('Sam');
  await page.screenshot({ path: info.outputPath('onboarding-3.png') });
  await intro.getByRole('button', { name: 'Get started' }).click();
  await expect(intro).toHaveCount(0);

  await page.reload();
  await expect(page.getByRole('button', { name: 'Create Room' })).toBeVisible();
  await expect(intro).toHaveCount(0);

  // Desks appear once someone else is there: join a friend's room.
  const ctx = await browser.newContext();
  open.push(ctx);
  const friend = await ctx.newPage();
  await friend.goto('/');
  await friend.getByRole('button', { name: 'Create Room' }).click();
  await page.goto(friend.url());
  // WebKit in Playwright on Windows has no WebRTC, so it can't get as far as the desks.
  if (info.project.name === 'webkit') return;
  await expect(page.getByTestId('you-orb')).toContainText('Sam (you)');
  await expect(friend.getByTestId('person-card')).toHaveAttribute('data-name', 'Sam');
});

test('Skip works, stays skipped, and About replays it without leaving the room', async ({
  browser,
}) => {
  const page = await fresh(browser);
  await page.goto('/');
  const intro = page.getByTestId('onboarding');
  await intro.getByRole('button', { name: 'Skip' }).click();
  await expect(intro).toHaveCount(0);
  await page.reload();
  await expect(page.getByRole('button', { name: 'Create Room' })).toBeVisible();
  await expect(intro).toHaveCount(0);

  await page.getByRole('button', { name: 'Create Room' }).click();
  const room = page.url();
  await page.getByTestId('settings').click();
  const replay = page.getByRole('button', { name: 'Show the introduction' });
  await replay.click();
  await expect(intro).toContainText('Step 1 of 3');
  await expect(intro).toBeFocused();
  await expect(page.getByTestId('settings-screen')).toBeVisible();
  // Escape closes only the introduction, and the keyboard goes back where it was.
  await page.keyboard.press('Escape');
  await expect(intro).toHaveCount(0);
  await expect(page.getByTestId('settings-screen')).toBeVisible();
  await expect(replay).toBeFocused();
  expect(page.url()).toBe(room);
});

test('works by keyboard, and an invite link opens its room afterwards', async ({ browser }) => {
  const page = await fresh(browser);
  await page.goto('/r/42#tiger-moon');
  const intro = page.getByTestId('onboarding');
  await expect(intro).toBeFocused();
  const next = intro.getByRole('button', { name: 'Next' });
  await next.focus();
  await page.keyboard.press('Enter');
  await expect(intro).toContainText('Step 2 of 3');
  await page.keyboard.press('Enter');
  await intro.getByLabel('Your name').fill('Sam');
  await page.keyboard.press('Enter');
  await expect(intro).toHaveCount(0);
  expect(page.url()).toContain('/r/42#tiger-moon');
});

test('iPhone in the browser: how to add it to the Home Screen', async ({ browser }, info) => {
  const page = await fresh(browser, { userAgent: IPHONE, viewport: { width: 390, height: 844 } });
  await page.goto('/');
  const intro = page.getByTestId('onboarding');
  await intro.getByRole('button', { name: 'Next' }).click();
  await intro.getByRole('button', { name: 'Next' }).click();
  await expect(intro).toContainText('Add to Home Screen');
  await expect(intro.getByRole('button', { name: 'Allow notifications' })).toHaveCount(0);
  await expect(intro.getByRole('button', { name: 'Get started' })).toBeInViewport();
  await page.screenshot({ path: info.outputPath('onboarding-iphone.png') });
});

test('installed iPhone app: notifications are asked for only by the button', async ({
  browser,
}, info) => {
  const page = await fresh(browser, {
    userAgent: IPHONE,
    viewport: { width: 390, height: 844 },
    colorScheme: 'dark',
  });
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'standalone', { get: () => true });
    const stub = {
      permission: 'default' as NotificationPermission,
      asked: 0,
      requestPermission() {
        stub.asked++;
        stub.permission = 'granted';
        return Promise.resolve(stub.permission);
      },
    };
    Object.defineProperty(window, 'Notification', { value: stub, configurable: true });
  });
  const asked = () =>
    page.evaluate(() => (window.Notification as unknown as { asked: number }).asked);
  await page.goto('/');
  const intro = page.getByTestId('onboarding');
  await intro.getByRole('button', { name: 'Next' }).click();
  await intro.getByRole('button', { name: 'Next' }).click();
  await expect(intro).not.toContainText('Add to Home Screen');
  const allow = intro.getByRole('button', { name: 'Allow notifications' });
  await expect(allow).toBeVisible();
  expect(await asked()).toBe(0);
  await page.screenshot({ path: info.outputPath('onboarding-installed.png') });
  await allow.click();
  await expect(intro).toContainText('Notifications are on.');
  expect(await asked()).toBe(1);
});
