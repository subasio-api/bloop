// A13: one settings screen; every choice survives a reload and takes effect; the connection test.
import { expect, test, type Browser, type Page } from '@playwright/test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

async function device(browser: Browser, viewport = { width: 1280, height: 900 }) {
  const ctx = await browser.newContext({ viewport });
  open.push(ctx);
  return ctx.newPage();
}

const settings = (page: Page) => page.getByTestId('settings').click();
const done = (page: Page) => page.getByRole('button', { name: 'Close settings' }).click();

async function pair(browser: Browser) {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  return [a, b] as const;
}

test('every setting is on one screen and survives a reload', async ({ browser }) => {
  const page = await device(browser);
  await page.goto('/');
  await settings(page);
  for (const name of [
    'You',
    'Notifications',
    'Look',
    'Privacy & security',
    'Connection test',
    'About',
  ])
    await expect(page.getByRole('region', { name, exact: true })).toBeVisible();
  // The defaults: nobody needs to visit.
  await expect(page.getByRole('radio', { name: 'System' })).toBeChecked();
  await expect(page.getByRole('radio', { name: 'Limited' })).toBeChecked();
  await expect(page.getByRole('checkbox', { name: 'Direct only' })).toHaveCount(0);
  await expect(page.getByRole('checkbox', { name: 'Private mode' })).not.toBeChecked();
  await expect(
    page.getByRole('checkbox', { name: 'Accept automatically from my verified devices' }),
  ).toBeDisabled();

  await page.getByLabel('Your name').fill('Sam');
  await page.getByLabel('This device’s name').fill('Work laptop');
  await page.getByRole('radio', { name: 'All' }).check();
  await page.getByRole('checkbox', { name: 'Discreet' }).uncheck();
  await page.getByRole('checkbox', { name: 'Play sounds' }).uncheck();
  await page.getByRole('radio', { name: 'Dark' }).check();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await page.getByRole('checkbox', { name: 'Reduce effects' }).check();
  await page.getByRole('checkbox', { name: 'Private mode' }).check();
  await page.getByRole('checkbox', { name: 'Ask me before receiving files' }).check();
  await page
    .getByRole('checkbox', { name: 'Accept automatically from my verified devices' })
    .uncheck();

  await page.reload();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(page.locator('html')).toHaveAttribute('data-reduce', 'true');
  await settings(page);
  await expect(page.getByLabel('Your name')).toHaveValue('Sam');
  await expect(page.getByLabel('This device’s name')).toHaveValue('Work laptop');
  await expect(page.getByRole('radio', { name: 'All' })).toBeChecked();
  await expect(page.getByRole('checkbox', { name: 'Discreet' })).not.toBeChecked();
  await expect(page.getByRole('checkbox', { name: 'Play sounds' })).not.toBeChecked();
  await expect(page.getByRole('radio', { name: 'Dark' })).toBeChecked();
  await expect(page.getByRole('checkbox', { name: 'Private mode' })).toBeChecked();
  await expect(page.getByRole('checkbox', { name: 'Ask me before receiving files' })).toBeChecked();
  await expect(
    page.getByRole('checkbox', { name: 'Accept automatically from my verified devices' }),
  ).not.toBeChecked();

  await page.getByRole('radio', { name: 'Light' }).check();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await expect(page.getByRole('region', { name: 'About' })).toContainText(/version \d+\.\d+\.\d+/);
  const about = page.getByRole('region', { name: 'About' });
  await expect(about).not.toContainText('Cloudflare');
  for (const who of ['Nostr relays', 'Relays', 'BitTorrent network', 'STUN servers', 'Tor'])
    await expect(about.getByTestId('who-sees-what')).toContainText(who);
  await about.getByText('Licence', { exact: true }).click();
  await expect(about.getByRole('link', { name: /full MIT licence/ })).toHaveAttribute(
    'href',
    /opensource\.org/,
  );
  await page.getByRole('button', { name: 'Check for updates' }).click();
  // The dev server has no service worker.
  await expect(page.getByText('can’t check for updates')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('settings-screen')).toHaveCount(0);
  await expect(page.getByTestId('settings')).toBeFocused();
});

test.describe('in a room', () => {
  test.beforeEach(({ browserName }) => {
    test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
  });

  test('names reach the others at once, and ask-first holds a file', async ({ browser }, info) => {
    const [a, b] = await pair(browser);
    await settings(a);
    await a.getByLabel('Your name').fill('Sam');
    await a.getByLabel('This device’s name').fill('Work laptop');
    await done(a);
    await expect(a.getByTestId('you-orb')).toContainText('Sam (you)');
    await expect(b.getByTestId('person-card')).toHaveAttribute('data-name', 'Sam');

    await settings(b);
    await b.getByRole('checkbox', { name: 'Ask me before receiving files' }).check();
    await done(b);
    mkdirSync(info.outputDir, { recursive: true });
    const path = join(info.outputDir, 'notes.txt');
    writeFileSync(path, 'a few notes');
    await a.getByTestId('file-input').setInputFiles(path);
    await expect(b.getByTestId('accept-file')).toBeVisible();
    await expect(b.getByTestId('inbox-file')).toContainText('Sam');
    await b.getByTestId('accept-file').click();
    await expect(b.getByTestId('save')).toBeVisible();

    // A name set before joining is there from the first hello.
    await a.reload();
    await expect(b.getByTestId('person-card')).toHaveAttribute('data-name', 'Sam');
  });

  test('verified devices can be removed, and Clear history empties the feed and chat', async ({
    browser,
  }) => {
    const [a, b] = await pair(browser);
    await a.getByLabel('Message or text to send').fill('keep this secret');
    await a.getByRole('button', { name: 'Send', exact: true }).click();
    await expect(b.getByTestId('inbox-text')).toContainText('keep this secret');
    await a.getByRole('textbox', { name: 'Chat message' }).fill('hello there');
    await a.getByRole('button', { name: 'Send chat message' }).click();
    await expect(b.getByTestId('chat-list')).toContainText('hello there');

    await b.getByRole('button', { name: /^Security with/ }).click();
    await b.getByRole('button', { name: 'They match', exact: true }).click();

    await settings(b);
    const remove = b.getByRole('button', { name: /from verified devices$/ });
    await expect(remove).toHaveCount(1);
    await remove.click();
    await expect(remove).toHaveCount(0);

    await b.getByRole('button', { name: 'Clear history' }).click();
    await expect(b.getByTestId('inbox-text')).toHaveCount(1);
    await b.getByRole('button', { name: 'Yes, clear it' }).click();
    await expect(b.getByText('History cleared.')).toBeVisible();
    await done(b);
    await expect(b.getByTestId('inbox-text')).toHaveCount(0);
    await expect(b.getByTestId('chat-list')).not.toContainText('hello there');
  });

  test('the connection test shows what works and the route in use', async ({ browser }, info) => {
    const [a] = await pair(browser);
    await settings(a);
    await expect(a.getByTestId('settings-screen')).toBeVisible();
    await a.screenshot({ path: info.outputPath('settings-desktop.png') });
    await a.getByRole('button', { name: 'Open connection test' }).click();
    await expect(a.getByText('Test finished.')).toBeVisible();
    await expect(a.getByTestId('test-local')).toContainText('Same network: works');
    await expect(a.getByTestId('test-routes')).toContainText(/Nearby|Direct/);
    await a.screenshot({ path: info.outputPath('connection-test.png') });
    await a.getByRole('button', { name: 'Back to settings' }).click();
    await expect(a.getByRole('region', { name: 'You', exact: true })).toBeVisible();
  });
});

test('the connection test runs offline without errors', async ({ browser }, info) => {
  const page = await device(browser, { width: 390, height: 844 });
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto('/');
  await settings(page);
  await expect(page.getByTestId('settings-screen')).toBeVisible();
  await page.screenshot({ path: info.outputPath('settings-phone.png') });
  await page.context().setOffline(true);
  errors.length = 0;
  await page.getByRole('button', { name: 'Open connection test' }).click();
  await expect(page.getByText('Test finished.')).toBeVisible();
  await expect(page.getByTestId('test-udp')).toContainText('not tested');
  await expect(page.getByTestId('test-routes')).toContainText('Open a room');
  await page.screenshot({ path: info.outputPath('connection-test-phone.png') });
  expect(errors).toEqual([]);
});
